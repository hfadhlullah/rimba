//! Saving into the Box: one gesture saves a picture, a link, a quote, a page or a file, shows
//! "Saved to Unsorted" with Undo, and lands in the Shelf.
//!
//! Rows live in the SQLite database (see `rimba-store`, `box_items.rs`); pictures and copies of
//! dropped files are kept in `<data>/box/`, a private folder (0700, files 0600) next to it, so
//! they still work offline and when the original is gone. A stored file's name is random plus an
//! extension; the only way to a file is `resolve`, which accepts nothing but such a name.
//!
//! Everything runs on the CEF UI thread, except the copy of a dropped file (a worker thread,
//! because a file can be 200 MB). Web pages reach none of this: the only inputs from a page are
//! the hover reports of `hint.rs` (they save nothing until a real click) and the og:image
//! address of the page being saved with Ctrl+D.

use cef::*;
use rimba_store::{BoxItem, Shelf};
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::messages::{self, BoxChanged, BoxItemInfo};
use crate::{tabs, toast, views};

/// The biggest file a drop copies into the Box.
pub const MAX_FILE: u64 = 200 * 1024 * 1024;
/// The biggest picture kept (after the browser decoded and re-encoded it).
const MAX_IMAGE: usize = 40 * 1024 * 1024;
/// A PNG bigger than this is stored as a JPEG when the source was one.
const PNG_LIMIT: usize = 3 * 1024 * 1024;
/// Longest text kept for a quote, a title, and the address a page may hand us.
const MAX_QUOTE: usize = 20_000;
const MAX_TITLE: usize = 300;
pub const MAX_URL: usize = 8192;
/// A dropped picture can be a data: URL with its pixels inside.
pub const MAX_DATA_URL: usize = 2_000_000;
/// How long Ctrl+D waits for the page to report its og:image.
const OG_WAIT_MS: i64 = 700;
/// How long a removed item's stored files are kept, so Undo finds them (the toast's 6 s plus a bit).
const UNDO_FILE_MS: i64 = 6500;

// ------------------------------------------------------------------ the stored files

/// `<data>/box/`.
pub fn dir() -> PathBuf {
    crate::app::data_dir().join("box")
}

/// A stored file's name: letters, digits, `-`, `_` and dots, one path component, never `..`,
/// never hidden. Names we make (`<24 hex>.<ext>`) always pass; nothing else does.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The path of stored file `name` inside `dir`: only for a valid name that is a plain file (not a
/// symbolic link, not a folder) directly in `dir`.
pub fn resolve_in(dir: &Path, name: &str) -> Option<PathBuf> {
    if !valid_name(name) {
        return None;
    }
    let path = dir.join(name);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    // Belt and braces: the file's real place is this folder.
    let real = path.canonicalize().ok()?;
    (real.parent()? == dir.canonicalize().ok()?).then_some(path)
}

/// `resolve_in` for the Box's folder.
pub fn resolve(name: &str) -> Option<PathBuf> {
    resolve_in(&dir(), name)
}

fn random_hex() -> String {
    let mut b = [0u8; 12];
    let ok = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .is_ok();
    if !ok {
        // No random source: time and a counter are still unique within this process.
        thread_local! { static N: Cell<u64> = const { Cell::new(0) }; }
        let n = N.with(|n| {
            n.set(n.get() + 1);
            n.get()
        });
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        b[..8].copy_from_slice(&(t ^ n.rotate_left(32)).to_le_bytes());
        b[8..].copy_from_slice(&(n as u32).to_le_bytes());
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// `.ext` for a file name's extension: lowercase letters and digits only, at most 8, else none.
fn extension_of(file_name: &str) -> String {
    let ext = Path::new(file_name)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !ext.is_empty() && ext.len() <= 8 && ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        format!(".{ext}")
    } else {
        String::new()
    }
}

/// Write a new file in `dir` (0600) with a random name and `ext` (`.png` or empty): into a
/// temporary file first, then renamed, so a stored name never points at half a file.
fn write_new(
    dir: &Path,
    ext: &str,
    write: impl FnOnce(&mut std::fs::File) -> std::io::Result<u64>,
) -> std::io::Result<(String, u64)> {
    let name = format!("{}{ext}", random_hex());
    let tmp = dir.join(format!(".tmp-{}", random_hex()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(&tmp)?;
    let done = write(&mut f).and_then(|n| f.sync_all().map(|_| n));
    drop(f);
    match done {
        Ok(n) => match std::fs::rename(&tmp, dir.join(&name)) {
            Ok(()) => Ok((name, n)),
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                Err(e)
            }
        },
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// Copy `from` to `to`, failing once more than `cap` bytes were read.
fn copy_capped(from: &mut impl Read, to: &mut impl Write, cap: u64) -> std::io::Result<u64> {
    let mut buf = vec![0u8; 256 * 1024];
    let mut total = 0u64;
    loop {
        let n = from.read(&mut buf)?;
        if n == 0 {
            return Ok(total);
        }
        total += n as u64;
        if total > cap {
            return Err(std::io::Error::other("over the size limit"));
        }
        to.write_all(&buf[..n])?;
    }
}

/// Delete every plain file in `dir` that is not in `keep` (and any half-written temporary file).
/// Returns how many went. Folders and anything that is not a plain file are left alone.
pub fn cleanup_in(dir: &Path, keep: &HashSet<String>) -> usize {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut gone = 0;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let plain = e.file_type().is_ok_and(|t| t.is_file());
        if plain && !keep.contains(&name) && std::fs::remove_file(e.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// Create the Box's folder and delete stored files no row points to (a save that crashed
/// half-way, a removal whose Undo window was cut short by a quit). Nothing is deleted when the
/// database cannot be read: an unreadable list is not an empty one.
pub fn init() {
    let d = dir();
    if let Err(e) = rimba_store::private_dir(&d) {
        return eprintln!("[box] cannot create {}: {e}", d.display());
    }
    match tabs::with_store(|s| s.box_files()) {
        Some(Ok(keep)) => {
            let n = cleanup_in(&d, &keep);
            if n > 0 {
                eprintln!("[box] removed {n} stored file(s) no item points to");
            }
        }
        Some(Err(e)) => eprintln!("[box] cannot list stored files, nothing cleaned up: {e}"),
        None => {}
    }
}

fn delete_files(it: &BoxItem) {
    for name in [&it.image, &it.file_name] {
        if let Some(p) = resolve(name) {
            let _ = std::fs::remove_file(p);
        }
    }
}

// ------------------------------------------------------------------ small helpers

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn clip(s: &str, max: usize) -> String {
    s.trim().chars().take(max).collect()
}

/// An address the Box takes: a web page or a web picture.
fn web_url(u: &str) -> bool {
    u.len() <= MAX_URL && tabs::linkable(u)
}

/// What the interface may be told of an address as a host: the host, else empty.
fn host_of(url: &str) -> String {
    rimba_store::host_of(url)
}

fn db<R>(
    what: &str,
    f: impl FnOnce(&rimba_store::Store) -> Result<R, rimba_store::Error>,
) -> Option<R> {
    match tabs::with_store(f) {
        Some(Ok(v)) => Some(v),
        Some(Err(e)) => {
            eprintln!("[box] cannot {what}: {e}");
            None
        }
        None => {
            eprintln!("[box] cannot {what}: no database");
            None
        }
    }
}

fn fail(text: &str) {
    toast::show(text, None);
}

// ------------------------------------------------------------------ telling the interface

pub fn info(it: &BoxItem) -> BoxItemInfo {
    BoxItemInfo {
        id: it.id as u32,
        kind: it.kind.clone(),
        title: it.title.clone(),
        url: it.url.clone(),
        text: it.text.chars().take(240).collect(),
        host: it.source_host.clone(),
        image: it.image.clone(),
        file_size: it.file_size.clamp(0, u32::MAX as i64) as u32,
        collection: it.collection_id.map(|c| c as u32),
        image_w: 0,
        image_h: 0,
    }
}

/// A card of the Box page: the picture's size too, so the masonry is laid out before the
/// pictures load, and a longer quote.
pub fn info_for_box(it: &BoxItem) -> BoxItemInfo {
    let mut i = info(it);
    i.text = it.text.chars().take(1200).collect();
    if !it.image.is_empty() {
        let (w, h) = image_dims(&it.image);
        i.image_w = w;
        i.image_h = h;
    }
    i
}

thread_local! {
    /// Sizes of stored pictures already read (a stored file never changes).
    static DIMS: RefCell<std::collections::HashMap<String, (u32, u32)>> =
        RefCell::new(std::collections::HashMap::new());
}

fn image_dims(name: &str) -> (u32, u32) {
    if let Some(d) = DIMS.with(|m| m.borrow().get(name).copied()) {
        return d;
    }
    let dims = resolve(name)
        .and_then(|p| {
            let mut head = Vec::new();
            std::fs::File::open(p)
                .ok()?
                .take(64 * 1024)
                .read_to_end(&mut head)
                .ok()?;
            image_size_of(&head)
        })
        .unwrap_or((0, 0));
    DIMS.with(|m| m.borrow_mut().insert(name.to_string(), dims));
    dims
}

/// Width and height of a PNG or JPEG, from the start of its bytes.
pub fn image_size_of(b: &[u8]) -> Option<(u32, u32)> {
    if b.len() >= 24 && b.starts_with(b"\x89PNG\r\n\x1a\n") {
        let w = u32::from_be_bytes(b[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(b[20..24].try_into().ok()?);
        return (w > 0 && h > 0).then_some((w, h));
    }
    if b.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < b.len() {
            if b[i] != 0xFF {
                i += 1;
                continue;
            }
            let m = b[i + 1];
            if m == 0xFF {
                i += 1; // fill byte
                continue;
            }
            if (0xD0..=0xD9).contains(&m) || m == 0x01 {
                i += 2; // a marker with no length
                continue;
            }
            let len = u16::from_be_bytes([b[i + 2], b[i + 3]]) as usize;
            // Start-of-frame markers hold the size (not DHT 0xC4, JPG 0xC8, DAC 0xCC).
            if (0xC0..=0xCF).contains(&m) && !matches!(m, 0xC4 | 0xC8 | 0xCC) {
                let h = u16::from_be_bytes([b[i + 5], b[i + 6]]) as u32;
                let w = u16::from_be_bytes([b[i + 7], b[i + 8]]) as u32;
                return (w > 0 && h > 0).then_some((w, h));
            }
            i += 2 + len;
        }
    }
    None
}

/// Send `box.changed` (the count, the newest saves, the Shelf's state) to the sidebar, the Box
/// and, while it is open, the command bar. `added` is the item that just landed.
pub fn emit(added: Option<u32>) {
    let Some(json) = changed_json(added) else {
        return;
    };
    views::emit_sidebar("box.changed", &json);
    views::emit_box("box.changed", &json);
    if views::with_ui(|ui| ui.cmd_open) {
        views::emit_cmd("box.changed", &json);
    }
}

/// Tell the command bar what the Box holds (it just opened).
pub fn emit_cmd() {
    if let Some(json) = changed_json(None) {
        views::emit_cmd("box.changed", &json);
    }
}

fn changed_json(added: Option<u32>) -> Option<String> {
    let (count, recent, collapsed) = tabs::with_store(|s| {
        (
            s.box_counts().map(|c| c.total).unwrap_or(0),
            s.box_list(Shelf::All, crate::settingsview::shelf_count() as usize, 0)
                .unwrap_or_default(),
            s.get_state("shelf_collapsed").as_deref() == Some("1"),
        )
    })?;
    Some(messages::to_json(&BoxChanged {
        count: count as u32,
        recent: recent.iter().map(info).collect(),
        added,
        shelf_collapsed: collapsed,
    }))
}

pub fn shelf_collapsed() -> bool {
    tabs::with_store(|s| s.get_state("shelf_collapsed").as_deref() == Some("1")).unwrap_or(false)
}

/// The collections, for the Settings page's "New throws go to" list (the counts are not needed).
pub fn collection_infos() -> Vec<crate::messages::CollectionInfo> {
    db("read the collections", |s| s.collections())
        .unwrap_or_default()
        .into_iter()
        .map(|c| crate::messages::CollectionInfo {
            id: c.id as u32,
            name: c.name,
            count: 0,
        })
        .collect()
}

/// The Shelf's grip or toggle: remember whether it is collapsed.
pub fn set_shelf_collapsed(on: bool) {
    db("remember the Shelf", |s| {
        s.set_state("shelf_collapsed", if on { "1" } else { "0" })
    });
    emit(None);
    crate::settingsview::emit_state();
}

// ------------------------------------------------------------------ saving

/// Insert the items, tell the Shelf, and show "Saved to Unsorted" with an Undo that takes them
/// all out again (rows and stored files). Returns the last one's id. `note` is added to the text when something was left out.
fn finish(items: Vec<BoxItem>, note: Option<String>) -> Option<i64> {
    let mut saved: Vec<BoxItem> = Vec::new();
    // "New throws go to": a collection that is gone falls back to Unsorted.
    let target = crate::settingsview::throw_to();
    let target_name = collection_name(target);
    for mut it in items {
        it.added_ms = now_ms();
        it.collection_id = target;
        match db("save the item", |s| s.box_insert(&it)) {
            Some(id) => {
                it.id = id;
                saved.push(it);
            }
            None => delete_files(&it),
        }
    }
    let Some(last) = saved.last() else {
        fail("Could not save that");
        return None;
    };
    eprintln!(
        "[box] saved {}: {}",
        saved
            .iter()
            .map(|i| format!("{} #{}", i.kind, i.id))
            .collect::<Vec<_>>()
            .join(", "),
        clip(&last.title, 60)
    );
    // The save flies into the Shelf; the Shelf lights the new tile when it arrives.
    let id = last.id;
    FLYING.with(|f| f.set(f.get() + 1));
    crate::flyer::throw(
        &last.image,
        &item_name(last),
        &last.kind,
        Box::new(move || {
            FLYING.with(|f| f.set(f.get() - 1));
            emit(Some(id as u32))
        }),
    );
    let mut text = if saved.len() == 1 {
        format!("Saved to {target_name}")
    } else {
        format!("Saved {} to {target_name}", saved.len())
    };
    if let Some(n) = note {
        text = format!("{text}. {n}");
    }
    toast::show(&text, Some(Box::new(move || undo(saved))));
    Some(id)
}

thread_local! {
    /// How many saves are on their way to the Shelf: it is told of them when they land.
    static FLYING: Cell<u32> = const { Cell::new(0) };
}

/// Save `item` now; its picture comes later (`add_picture`), so a drop never waits for the network.
/// Returns the item with its id.
fn finish_bare(mut item: BoxItem) -> Option<BoxItem> {
    item.id = finish(vec![item.clone()], None)?;
    Some(item)
}

/// The picture of an item saved without one has arrived.
fn add_picture(id: i64, name: String) {
    if db("add the picture", |s| s.box_set_image(id, &name)) != Some(true) {
        // Undone or removed meanwhile.
        if let Some(p) = resolve(&name) {
            let _ = std::fs::remove_file(p);
        }
        return;
    }
    eprintln!("[box] picture added to #{id}");
    if FLYING.with(Cell::get) == 0 {
        emit(None);
    }
}

/// Undo of a save: the rows and their stored files go at once.
fn undo(saved: Vec<BoxItem>) {
    for it in &saved {
        // The row as it is now: its picture may have come after the save.
        if let Some(row) = db("undo the save", |s| s.box_remove(it.id)) {
            delete_files(row.as_ref().unwrap_or(it));
        }
    }
    emit(None);
}

/// Whether a picture's address is one Rimba can fetch through the page: the web, a `data:`
/// picture of a sane size, or a `blob:` the page made.
fn image_src(src: &str) -> bool {
    let lower = src.trim_start().to_ascii_lowercase();
    web_url(src)
        || (src.len() <= MAX_DATA_URL && lower.starts_with("data:image/"))
        || (src.len() <= MAX_URL && lower.starts_with("blob:"))
}

/// A link: the address and the text it had. Any address is kept (a `file:`, `ftp:` or
/// `about:` link too); only a web one opens as a tab from the Box later. A picture's own address
/// (`data:`, `blob:`) is saved as the picture.
pub fn save_link(url: &str, title: &str) {
    let url = url.trim();
    if url.is_empty() {
        return fail("Nothing to save here");
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("data:image/") || lower.starts_with("blob:") {
        if let Some(tab) = crate::views::shown_tab() {
            return save_image(tab, url, title);
        }
    }
    let url: String = url.chars().take(MAX_URL).collect();
    let url = url.as_str();
    let host = host_of(url);
    let item = BoxItem {
        kind: "link".into(),
        title: clip(title, MAX_TITLE),
        url: url.to_string(),
        source_host: host,
        ..Default::default()
    };
    // A link whose picture is known from its address alone (a YouTube video) gets it.
    if let (Some(src), Some(tab)) = (known_thumbnail(url), crate::views::shown_tab()) {
        if let Some(item) = finish_bare(item) {
            fetch_image(tab, &src, item, false);
        }
        return;
    }
    // Any other web link: the picture its page shows when shared (og:image), read from the
    // page's head, is added when it comes.
    if let (true, Some(tab)) = (
        url.starts_with("https://") || url.starts_with("http://"),
        crate::views::shown_tab(),
    ) {
        if let Some(item) = finish_bare(item) {
            fetch_preview(tab, url, item);
        }
        return;
    }
    finish(vec![item], None);
}

/// The most a link's page is read for its picture, and how long it is waited for.
const PREVIEW_MAX: usize = 1_500_000;
const PREVIEW_WAIT_MS: i64 = 5000;

struct Preview {
    tab: u32,
    item: BoxItem,
    body: Vec<u8>,
    done: bool,
    req: Option<Urlrequest>,
}

wrap_urlrequest_client! {
    struct PreviewClient {
        state: std::rc::Rc<RefCell<Preview>>,
    }

    impl UrlrequestClient {
        fn on_download_data(&self, request: Option<&mut Urlrequest>, data: *const u8, data_length: usize) {
            if data.is_null() || data_length == 0 {
                return;
            }
            let bytes = unsafe { std::slice::from_raw_parts(data, data_length) };
            let enough = {
                let mut st = self.state.borrow_mut();
                st.body.extend_from_slice(bytes);
                st.body.len() >= PREVIEW_MAX || head_ended(&st.body)
            };
            if enough {
                // The picture is in the head: the rest of the page is not needed.
                preview_done(&self.state);
                if let Some(r) = request {
                    r.cancel();
                }
            }
        }

        fn on_request_complete(&self, _request: Option<&mut Urlrequest>) {
            preview_done(&self.state);
        }
    }
}

fn head_ended(body: &[u8]) -> bool {
    let tail = body.len().saturating_sub(64 * 1024 + 8);
    body[tail..]
        .windows(7)
        .any(|w| w.eq_ignore_ascii_case(b"</head>"))
}

fn fetch_preview(tab: u32, url: &str, item: BoxItem) {
    let state = std::rc::Rc::new(RefCell::new(Preview {
        tab,
        item,
        body: Vec::new(),
        done: false,
        req: None,
    }));
    let Some(mut request) = request_create() else {
        return;
    };
    request.set_url(Some(&CefString::from(url)));
    request.set_method(Some(&CefString::from("GET")));
    let mut client = PreviewClient::new(state.clone());
    let mut ctx = request_context_get_global_context();
    let Some(req) = urlrequest_create(Some(&mut request), Some(&mut client), ctx.as_mut()) else {
        return;
    };
    state.borrow_mut().req = Some(req);
    let token = PREVIEW_TOKEN.with(|t| {
        t.set(t.get().wrapping_add(1));
        t.get()
    });
    PREVIEWS.with(|p| p.borrow_mut().insert(token, state));
    crate::bridge::post_ui_delayed(PREVIEW_WAIT_MS, move || {
        let Some(late) = PREVIEWS.with(|p| p.borrow_mut().remove(&token)) else {
            return;
        };
        let req = late.borrow_mut().req.take();
        if !late.borrow().done {
            eprintln!("[box] no page picture in time");
            preview_done(&late);
        }
        if let Some(r) = req {
            r.cancel();
        }
    });
}

thread_local! {
    /// Link pages being read for their picture, by token (until their time is up).
    static PREVIEWS: RefCell<std::collections::HashMap<u32, std::rc::Rc<RefCell<Preview>>>> =
        RefCell::new(std::collections::HashMap::new());
    static PREVIEW_TOKEN: Cell<u32> = const { Cell::new(0) };
}

thread_local! {
    /// The link a page drag started on and the picture shown with it there (see drop.rs).
    static DRAG_PICTURE: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
}

pub fn set_drag_picture(link: &str, pic: String) {
    DRAG_PICTURE.with(|d| *d.borrow_mut() = (link.to_string(), pic));
}

/// The picture the page showed with `url` when it was dragged, if it was.
fn drag_picture(url: &str) -> Option<String> {
    DRAG_PICTURE.with(|d| {
        let d = d.borrow();
        (d.0 == url && !d.1.is_empty()).then(|| d.1.clone())
    })
}

/// The page's head is in (or the time is up): the saved link gets its picture, if it has one.
fn preview_done(state: &std::rc::Rc<RefCell<Preview>>) {
    let (tab, item, src) = {
        let mut st = state.borrow_mut();
        if st.done {
            return;
        }
        st.done = true;
        let base = st.item.url.clone();
        let src =
            page_picture(&String::from_utf8_lossy(&st.body), &base).or_else(|| drag_picture(&base));
        st.body = Vec::new();
        (st.tab, st.item.clone(), src)
    };
    if let Some(src) = src {
        fetch_image(tab, &src, item, false);
    }
}

/// The og:image (else twitter:image) of a page's HTML, made absolute against `base`.
fn page_picture(html: &str, base: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    for key in [
        "og:image:secure_url",
        "og:image",
        "og:image:url",
        "twitter:image",
    ] {
        let mut from = 0;
        while let Some(at) = lower[from..].find("<meta") {
            let start = from + at;
            let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
            let tag = &html[start..end];
            from = end;
            let name = attr(tag, "property").or_else(|| attr(tag, "name"));
            if name.is_some_and(|n| n.eq_ignore_ascii_case(key)) {
                if let Some(c) = attr(tag, "content").filter(|c| !c.trim().is_empty()) {
                    let c = c.trim().replace("&amp;", "&");
                    let abs = absolute(&c, base)?;
                    if web_url(&abs) {
                        return Some(abs);
                    }
                }
            }
        }
    }
    None
}

/// An attribute's value in one tag (`name="v"`, `name='v'` or `name=v`).
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name) {
        let i = from + at;
        from = i + name.len();
        let before_ok = i == 0 || lower.as_bytes()[i - 1].is_ascii_whitespace();
        let rest = lower[from..].trim_start();
        if !before_ok || !rest.starts_with('=') {
            continue;
        }
        let vstart = tag.len() - rest.len() + 1;
        let v = tag[vstart..].trim_start();
        let off = tag.len() - v.len();
        return match v.chars().next()? {
            q @ ('"' | '\'') => {
                let close = v[1..].find(q)?;
                Some(&tag[off + 1..off + 1 + close])
            }
            _ => {
                let close = v
                    .find(|c: char| c.is_ascii_whitespace() || c == '/')
                    .unwrap_or(v.len());
                Some(&tag[off..off + close])
            }
        };
    }
    None
}

/// `src` against the page address: absolute, protocol-relative or rooted.
fn absolute(src: &str, base: &str) -> Option<String> {
    if src.starts_with("https://") || src.starts_with("http://") {
        return Some(src.to_string());
    }
    let scheme_end = base.find("://")?;
    if let Some(rest) = src.strip_prefix("//") {
        return Some(format!("{}//{rest}", &base[..scheme_end + 1]));
    }
    let host_end = base[scheme_end + 3..]
        .find('/')
        .map_or(base.len(), |i| scheme_end + 3 + i);
    if src.starts_with('/') {
        return Some(format!("{}{src}", &base[..host_end]));
    }
    None
}

/// The picture of a page that its address alone gives: a YouTube video's thumbnail. YouTube
/// changes pages without reloading, so the og:image in the page can be the first video's.
fn known_thumbnail(url: &str) -> Option<String> {
    let after = url.split_once("://")?.1;
    let (host, rest) = after.split_once('/').unwrap_or((after, ""));
    let host = host.split(':').next()?.to_ascii_lowercase();
    let host = host
        .strip_prefix("www.")
        .or(host.strip_prefix("m."))
        .unwrap_or(&host)
        .to_string();
    let path = rest.split(['?', '#']).next().unwrap_or("");
    let query = rest
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(""))
        .unwrap_or("");
    let id = match host.as_str() {
        "youtu.be" => path.split('/').next().map(str::to_string),
        "youtube.com" | "music.youtube.com" => {
            if path == "watch" {
                query
                    .split('&')
                    .find_map(|kv| kv.strip_prefix("v="))
                    .map(str::to_string)
            } else {
                ["shorts/", "live/", "embed/"]
                    .iter()
                    .find_map(|p| path.strip_prefix(p))
                    .and_then(|r| r.split('/').next())
                    .map(str::to_string)
            }
        }
        _ => None,
    }?;
    let ok = (6..=20).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"))
}

/// Selected text: a quote, with the page it came from.
pub fn save_quote(text: &str) {
    let text: String = text.trim().chars().take(MAX_QUOTE).collect();
    if text.is_empty() {
        return fail("Nothing to save here");
    }
    let (url, title) = match tabs::shown_page() {
        Some((_, url, title, _)) if web_url(&url) => (url, title),
        _ => (String::new(), String::new()),
    };
    finish(
        vec![BoxItem {
            kind: "quote".into(),
            title: clip(&title, MAX_TITLE),
            text,
            source_host: host_of(&url),
            url,
            ..Default::default()
        }],
        None,
    );
}

/// A picture on tab `tab`'s page. Rust fetches it through that page's own browser (cookies and
/// logins apply) and keeps a PNG or JPEG copy. Only http(s) and small data: addresses.
pub fn save_image(tab: u32, src: &str, title: &str) {
    if !image_src(src) {
        eprintln!("[box] refused a picture address: {:.60}", src);
        return fail("Only web pictures can be saved");
    }
    let (url, _, _) = tabs::page_state(tab).unwrap_or_default();
    let page = if web_url(&url) { url } else { String::new() };
    let name = if title.trim().is_empty() {
        file_name_in(src)
    } else {
        clip(title, MAX_TITLE)
    };
    fetch_image(
        tab,
        src,
        BoxItem {
            kind: "image".into(),
            title: name,
            source_host: host_of(&page),
            url: page,
            ..Default::default()
        },
        true,
    );
}

/// The page menu's "Take screenshot": what tab `tab`'s page shows, as a PNG, saved as a picture
/// with the page it was taken of.
pub fn save_screenshot(tab: u32, png: Vec<u8>) {
    if png.len() > MAX_IMAGE || image_size_of(&png).is_none() {
        return screenshot_failed();
    }
    let (url, title, _) = tabs::page_state(tab).unwrap_or_default();
    let page = if web_url(&url) { url } else { String::new() };
    let stored = write_new(&dir(), ".png", |f| {
        f.write_all(&png).map(|_| png.len() as u64)
    });
    let Ok((name, _)) = stored else {
        return screenshot_failed();
    };
    finish(
        vec![BoxItem {
            kind: "image".into(),
            title: clip(&format!("Screenshot of {}", title.trim()), MAX_TITLE),
            image: name,
            source_host: host_of(&page),
            url: page,
            ..Default::default()
        }],
        None,
    );
}

pub fn screenshot_failed() {
    fail("Could not take a screenshot");
}

/// The last part of a picture's address, for a title when the page gave none.
fn file_name_in(src: &str) -> String {
    if src.starts_with("data:") || src.starts_with("blob:") {
        return String::new();
    }
    let path = src.split(['?', '#']).next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    clip(last, MAX_TITLE)
}

// `required`: a picture the user asked for, so failing says so. The picture of a link or a page is
// optional: the item is saved already (it has an id) and gets it now.
wrap_download_image_callback! {
    struct SaveImage {
        item: BoxItem,
        src: String,
        required: bool,
    }

    impl DownloadImageCallback {
        fn on_download_image_finished(
            &self,
            _image_url: Option<&CefString>,
            http_status_code: i32,
            image: Option<&mut Image>,
        ) {
            let lower = self.src.to_ascii_lowercase();
            let data_url = lower.starts_with("data:") || lower.starts_with("blob:");
            let good = (200..300).contains(&http_status_code) || (data_url && http_status_code == 0);
            let (item, src, required) = (self.item.clone(), self.src.clone(), self.required);
            let Some(image) = image.filter(|_| good) else {
                let why = Err("the picture could not be fetched".to_string());
                return picture_stored(item, &src, required, why);
            };
            // Not on this thread: a photo of 4K takes seconds, and Rimba stood still for them.
            let image = Pixels(image.clone());
            let (item2, src2) = (item.clone(), src.clone());
            let spawned = std::thread::Builder::new()
                .name("box-picture".into())
                .spawn(move || {
                    let stored = encode_and_store(image, &src);
                    crate::bridge::post_ui(move || picture_stored(item, &src, required, stored));
                });
            if let Err(e) = spawned {
                picture_stored(item2, &src2, required, Err(e.to_string()));
            }
        }
    }
}

/// A picture on its way to the thread that encodes it. CEF's image may be read on any thread of
/// the browser process (its counter and its pixels are behind a lock of its own).
struct Pixels(Image);
unsafe impl Send for Pixels {}

/// The picture is in the Box's folder (its file name) or is not to be had.
fn picture_stored(mut item: BoxItem, src: &str, required: bool, stored: Result<String, String>) {
    match stored {
        Ok(name) if item.id != 0 => add_picture(item.id, name),
        Ok(name) => {
            item.image = name;
            finish(vec![item], None);
        }
        Err(why) => {
            eprintln!("[box] no picture from {src:.80}: {why}");
            if required {
                fail("Could not save that picture");
            }
        }
    }
}

/// The decoded picture as a PNG (a JPEG when the source was a JPEG and the PNG is big), stored.
fn encode_and_store(image: Pixels, src: &str) -> Result<String, String> {
    let image = image.0;
    let (w, h) = (image.width(), image.height());
    if w == 0 || h == 0 || w > 20_000 || h > 20_000 {
        return Err(format!("odd size {w}x{h}"));
    }
    let take = |b: Option<BinaryValue>| -> Vec<u8> {
        let Some(b) = b else { return Vec::new() };
        let mut bytes = vec![0u8; b.size()];
        b.data(Some(&mut bytes), 0);
        bytes
    };
    let (mut pw, mut ph) = (0, 0);
    let lower = src.to_ascii_lowercase();
    let jpeg_source = lower.starts_with("data:image/jpeg")
        || lower
            .split(['?', '#'])
            .next()
            .is_some_and(|p| p.ends_with(".jpg") || p.ends_with(".jpeg"));
    // A photo takes more than a byte a pixel as a PNG: a big one is not made one first.
    let photo = jpeg_source && w * h > PNG_LIMIT;
    let mut bytes = Vec::new();
    let mut ext = ".png";
    if !photo {
        bytes = take(image.as_png(1.0, 1, Some(&mut pw), Some(&mut ph)));
    }
    if photo || (bytes.len() > PNG_LIMIT && jpeg_source) {
        let jpeg = take(image.as_jpeg(1.0, 90, Some(&mut pw), Some(&mut ph)));
        if !jpeg.is_empty() && (photo || jpeg.len() < bytes.len()) {
            bytes = jpeg;
            ext = ".jpg";
        }
    }
    if bytes.is_empty() {
        return Err("no pixels".into());
    }
    if bytes.len() > MAX_IMAGE {
        return Err(format!("too big ({} bytes)", bytes.len()));
    }
    write_new(&dir(), ext, |f| {
        f.write_all(&bytes).map(|_| bytes.len() as u64)
    })
    .map(|(name, _)| name)
    .map_err(|e| e.to_string())
}

fn fetch_image(tab: u32, src: &str, item: BoxItem, required: bool) {
    let mut started = false;
    tabs::with_tab_browser(tab, |b| {
        if let Some(host) = b.host() {
            let mut cb = SaveImage::new(item.clone(), src.to_string(), required);
            // Not a favicon: the page's cookies are sent. 0: no size limit, checked after.
            host.download_image(Some(&CefString::from(src)), 0, 0, 0, Some(&mut cb));
            started = true;
        }
    });
    if !started && required {
        fail("Could not save that picture");
    }
}

// ---- files dropped from the desktop

/// Copy each dropped file into the Box on a worker thread, then save them together. `names`
/// is what the drop zone's page saw (file names); only a path whose name is among them is taken:
/// the paths come from CEF's drag data, not from the web layer, and this is the cross-check.
pub fn save_files(paths: Vec<PathBuf>, names: &str) {
    let wanted: HashSet<&str> = names.split('\n').filter(|n| !n.is_empty()).collect();
    let paths: Vec<PathBuf> = paths
        .into_iter()
        .filter(|p| {
            wanted.is_empty()
                || p.file_name()
                    .is_some_and(|n| wanted.contains(n.to_string_lossy().as_ref()))
        })
        .take(20)
        .collect();
    if paths.is_empty() {
        eprintln!("[box] a file was dropped but its location is unknown");
        return fail("Could not read where that file is");
    }
    let spawned = std::thread::Builder::new()
        .name("box-copy".into())
        .spawn(move || {
            let mut items = Vec::new();
            let mut refused: Vec<String> = Vec::new();
            for p in &paths {
                match copy_one(p) {
                    Ok(it) => items.push(it),
                    Err(why) => {
                        eprintln!("[box] not saved: {}: {why}", p.display());
                        refused.push(why);
                    }
                }
            }
            crate::bridge::post_ui(move || files_copied(items, refused));
        });
    if spawned.is_err() {
        fail("Could not save that file");
    }
}

/// One dropped file: a plain file up to the cap, copied. The error is what the toast says.
fn copy_one(path: &Path) -> Result<BoxItem, String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let meta =
        std::fs::metadata(path).map_err(|_| format!("{} could not be read", clip(&name, 60)))?;
    if !meta.is_file() {
        return Err("Folders cannot be saved".into());
    }
    if meta.len() > MAX_FILE {
        return Err(format!("{} is over 200 MB, not saved", clip(&name, 60)));
    }
    let mut src =
        std::fs::File::open(path).map_err(|_| format!("{} could not be read", clip(&name, 60)))?;
    let (stored, size) = write_new(&dir(), &extension_of(&name), |f| {
        copy_capped(&mut src, f, MAX_FILE)
    })
    .map_err(|e| {
        if e.to_string().contains("size limit") {
            format!("{} is over 200 MB, not saved", clip(&name, 60))
        } else {
            format!("{} could not be copied", clip(&name, 60))
        }
    })?;
    Ok(BoxItem {
        kind: "file".into(),
        title: clip(&name, MAX_TITLE),
        file_name: stored,
        file_size: size as i64,
        ..Default::default()
    })
}

fn files_copied(items: Vec<BoxItem>, refused: Vec<String>) {
    if items.is_empty() {
        return fail(
            refused
                .first()
                .map_or("Could not save that file", |s| s.as_str()),
        );
    }
    let note = (!refused.is_empty()).then(|| format!("{} left out", refused.len()));
    finish(items, note);
}

// ------------------------------------------------------------------ the page (Ctrl+D)

struct OgRequest {
    token: u32,
    tab: u32,
    url: String,
    title: String,
}

thread_local! {
    static OG: RefCell<Option<OgRequest>> = const { RefCell::new(None) };
    static OG_TOKEN: Cell<u32> = const { Cell::new(0) };
}

/// Finds the picture for a saved page: its og:image, when that is about this page. It is not when
/// the page was reached without a load (the tag is the first page's), when og:url names another
/// address, or when it is the site's own share picture or logo (Pinterest gives one to people who
/// are signed in). Then the main picture in view: the largest one, if it takes a fair part of the
/// window. With neither, an og:image that is only the site's is still better than none; one of
/// another page is not.
const PICTURE_JS: &str = r#"(()=>{
  let pick = '';
  try {
    const meta = (...n) => { for (const k of n) { const m = document.querySelector('meta[property="' + k + '"],meta[name="' + k + '"]'); if (m && m.content) return m.content; } return ''; };
    const abs = u => { try { return u ? new URL(u, location.href) : null; } catch (e) { return null; } };
    const path = u => u.pathname.replace(/\/+$/, '');
    const og = abs(meta('og:image', 'og:image:url')), at = abs(meta('og:url'));
    const nav = abs((performance.getEntriesByType('navigation')[0] || {}).name);
    const names = !!at && path(at) === path(location);
    const moved = !!nav && /^http/.test(nav.protocol) && !names && (path(nav) !== path(location) || (!!location.search && nav.search !== location.search));
    const other = moved || (!!at && !names);
    const site = !!og && /share[-_]?image|facebook[-_]share|og[-_]?default|default[-_](og|share|image)|placeholder|(^|[-_/.])logo([-_.]|$)/i.test(og.pathname);
    if (og && !other && !site) pick = og.href;
    else {
      let best = 0;
      for (const e of document.querySelectorAll('img,video[poster]')) {
        const u = abs(e.tagName === 'IMG' ? e.currentSrc || e.src : e.poster);
        if (!u || !/^https?:$/.test(u.protocol)) continue;
        const r = e.getBoundingClientRect();
        const w = Math.min(r.right, innerWidth) - Math.max(r.left, 0), h = Math.min(r.bottom, innerHeight) - Math.max(r.top, 0);
        if (r.width < 200 || r.height < 120 || w <= 0 || h <= 0 || w * h <= best) continue;
        if (!e.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) continue;
        best = w * h; pick = u.href;
      }
      if (best < innerWidth * innerHeight * 0.06) pick = '';
      if (!pick && og && !moved) pick = og.href;
    }
  } catch (e) {}
  console.debug('__REPLY__' + pick);
})()"#;

/// Prefix of the console message the page's og:image reply comes in.
pub const MSG_OG: &str = "__rimba:og:";

/// Ctrl+D and "Save this page": the shown page, with its title, address and og:image.
pub fn save_page() {
    save_page_of(tabs::shown_page());
}

/// The page menu's Box button: the page the menu was opened on, as it was then (`page` is
/// `tabs::page_state` of `tab` at the right-click), even if it has moved on since.
pub fn save_menu_page(tab: u32, page: Option<(String, String, bool)>) {
    save_page_of(page.map(|(url, title, failed)| (tab, url, title, failed)));
}

/// A tab dragged out of the sidebar and dropped on the zone: that tab's page (not the shown one).
pub fn save_tab(tab: u32) {
    save_page_of(tabs::page_state(tab).map(|(url, title, failed)| (tab, url, title, failed)));
}

/// The name of the collection new saves go to ("Unsorted" by default), for the zone and the toast.
pub fn throw_target_name() -> String {
    collection_name(crate::settingsview::throw_to())
}

fn save_page_of(page: Option<(u32, String, String, bool)>) {
    // Any page that loaded (a `file:` page or a PDF too); not an empty tab, not an error page,
    // not one of Rimba's or Chromium's own views.
    let page = page.filter(|(_, url, _, failed)| {
        let u = url.trim().to_ascii_lowercase();
        let own = [
            "rimba:",
            "chrome:",
            "chrome-extension:",
            "devtools:",
            "about:",
        ]
        .iter()
        .any(|s| u.starts_with(s));
        !failed && !u.is_empty() && !own && u.len() <= MAX_URL
    });
    let Some((tab, url, title, _)) = page else {
        return fail("Nothing to save here");
    };
    let token = OG_TOKEN.with(|t| {
        t.set(t.get().wrapping_add(1));
        t.get()
    });
    OG.with(|o| {
        *o.borrow_mut() = Some(OgRequest {
            token,
            tab,
            url,
            title,
        })
    });
    // Ask the page: its reply is a console message, answered by `og_reported`.
    let js = PICTURE_JS.replace("__REPLY__", &format!("{MSG_OG}{token}:"));
    tabs::with_tab_browser(tab, |b| {
        if let Some(f) = b.main_frame() {
            f.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
        }
    });
    // A page that never answers (a viewer, a hung script) is saved without a picture.
    crate::bridge::post_ui_delayed(OG_WAIT_MS, move || finish_page(token, None));
}

/// The page answered with its og:image address (possibly empty). Only the reply to the newest
/// request counts, and only from the tab it was asked of; anything else is ignored.
pub fn og_reported(tab: u32, message: &str) {
    let Some(rest) = message.strip_prefix(MSG_OG) else {
        return;
    };
    let Some((token, url)) = rest.split_once(':') else {
        return;
    };
    let Ok(token) = token.parse::<u32>() else {
        return;
    };
    let matches = OG.with(|o| {
        o.borrow()
            .as_ref()
            .is_some_and(|r| r.token == token && r.tab == tab)
    });
    if matches {
        finish_page(token, Some(url.to_string()));
    }
}

/// Save the page for request `token` once, whichever of the reply and the timeout comes first.
fn finish_page(token: u32, og: Option<String>) {
    let req = OG.with(|o| {
        let mut o = o.borrow_mut();
        if o.as_ref().is_some_and(|r| r.token == token) {
            o.take()
        } else {
            None
        }
    });
    let Some(r) = req else { return };
    let item = BoxItem {
        kind: "page".into(),
        title: clip(&r.title, MAX_TITLE),
        source_host: host_of(&r.url),
        url: r.url,
        ..Default::default()
    };
    match known_thumbnail(&item.url).or(og.filter(|u| web_url(u))) {
        Some(src) => {
            if let Some(item) = finish_bare(item) {
                fetch_image(r.tab, &src, item, false);
            }
        }
        None => {
            finish(vec![item], None);
        }
    }
}

// ------------------------------------------------------------------ opening

fn item_by_id(id: u32) -> Option<BoxItem> {
    tabs::with_store(|s| s.box_get(id as i64).ok().flatten()).flatten()
}

/// A card of the Shelf was clicked. Links and pages open as a new tab; pictures, quotes and
/// files open in the Box, focused on that card.
pub fn open(id: u32) {
    let Some(it) = item_by_id(id) else { return };
    match it.kind.as_str() {
        "link" | "page" if web_url(&it.url) => {
            tabs::open(&it.url, true, None);
        }
        _ => crate::boxview::open(Some(id)),
    }
}

/// "Box N ›": the Box page.
pub fn show() {
    crate::boxview::open(None);
}

/// The page an item came from or points to, when it has one a tab can show.
fn page_of(it: &BoxItem) -> Option<String> {
    web_url(&it.url).then(|| it.url.clone())
}

/// A card was opened as a tab (a click on a link or page card, or the card dragged onto the
/// sidebar's tab list): its page in a new tab. A picture or a quote opens the page it came from;
/// a file has none.
pub fn open_as_tab(id: u32) {
    let Some(it) = item_by_id(id) else { return };
    match page_of(&it) {
        Some(url) => {
            tabs::open(&url, true, None);
        }
        None => toast::show("Nothing to open as a tab", None),
    }
}

/// What the flyer shows for a card carried out of the Box: its picture, else a chip with its name.
pub fn flyer_for(id: u32) -> crate::messages::FlyerShow {
    match item_by_id(id) {
        Some(it) if !it.image.is_empty() => crate::messages::FlyerShow {
            kind: "image".into(),
            title: item_name(&it),
            src: format!("rimba://ui/_box/{}", it.image),
        },
        Some(it) => crate::messages::FlyerShow {
            kind: "chip".into(),
            title: item_name(&it),
            src: String::new(),
        },
        None => crate::messages::FlyerShow {
            kind: "chip".into(),
            title: String::new(),
            src: String::new(),
        },
    }
}

/// File types the system would run rather than show: never handed to `xdg-open`.
const NOT_OPENED: &[&str] = &[
    "desktop", "sh", "bash", "run", "appimage", "bin", "exe", "bat", "jar",
];

/// The stored file `name` of `dir` if it may be opened with the system's app: a stored file
/// inside `dir` (never a path) that is not a kind the system would run.
pub fn openable_in(dir: &Path, name: &str) -> Option<PathBuf> {
    let path = resolve_in(dir, name)?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    (!NOT_OPENED.contains(&ext.as_str())).then_some(path)
}

/// A file card was opened: the system's default app, through `xdg-open`, for a stored file only.
pub fn open_file(id: u32) {
    let Some(it) = item_by_id(id) else { return };
    let Some(path) = (it.kind == "file")
        .then(|| openable_in(&dir(), &it.file_name))
        .flatten()
    else {
        return toast::show("That file cannot be opened from here", None);
    };
    eprintln!("[box] xdg-open {}", path.display());
    match crate::platform::open_command(&path)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
    {
        // Wait for it somewhere else, so it does not stay a zombie.
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => {
            eprintln!("[box] cannot run xdg-open: {e}");
            toast::show("Could not open the file", None);
        }
    }
}

// ------------------------------------------------------------------ changing the Box

fn item_name(it: &BoxItem) -> String {
    let t = if it.kind == "quote" && !it.text.is_empty() {
        &it.text
    } else {
        &it.title
    };
    if t.trim().is_empty() {
        "Item".to_string()
    } else {
        clip(t, 40)
    }
}

fn collection_name(id: Option<i64>) -> String {
    match id {
        None => "Unsorted".to_string(),
        Some(c) => db("read the collections", |s| s.collections())
            .and_then(|v| v.into_iter().find(|x| x.id == c).map(|x| x.name))
            .unwrap_or_else(|| "Unsorted".to_string()),
    }
}

/// The latest remove generation per item id (see `remove`).
static REMOVE_GEN: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<i64, u64>>> =
    std::sync::LazyLock::new(Default::default);

/// Remove an item with Undo. Its stored files are deleted only after the Undo window, so Undo
/// finds them.
pub fn remove(id: u32) {
    let Some(it) = db("remove the item", |s| s.box_remove(id as i64)).flatten() else {
        return;
    };
    emit(None);
    // Each remove of this item gets a new generation; only the latest one's timer may delete
    // the files (remove, Undo, remove again must not lose them while the second Undo is live).
    let generation = {
        let mut g = REMOVE_GEN.lock().unwrap_or_else(|e| e.into_inner());
        let n = g.entry(it.id).or_insert(0);
        *n += 1;
        *n
    };
    let keep = it.clone();
    toast::show(
        &format!("{} removed", item_name(&it)),
        Some(Box::new(move || {
            if db("put the item back", |s| s.box_restore(&keep)).is_some() {
                emit(None);
            }
        })),
    );
    crate::bridge::post_ui_delayed(UNDO_FILE_MS, move || {
        // A later remove of the same item owns the files now.
        {
            let mut g = REMOVE_GEN.lock().unwrap_or_else(|e| e.into_inner());
            if g.get(&it.id) != Some(&generation) {
                return;
            }
            g.remove(&it.id);
        }
        // Still gone (not restored): now its files can go too.
        if db("check the item", |s| s.box_get(it.id))
            .flatten()
            .is_none()
        {
            delete_files(&it);
        }
    });
}

/// Move an item to a collection (`to` none: Unsorted). The toast's Undo moves it back.
pub fn move_item(id: u32, to: Option<u32>) {
    let Some(it) = item_by_id(id) else { return };
    let to = to.map(|c| c as i64);
    if it.collection_id == to {
        return;
    }
    if db("move the item", |s| s.box_move(id as i64, to)).is_none() {
        return;
    }
    // The collection may be gone (a stale picker): the item is Unsorted then.
    let landed = item_by_id(id).and_then(|i| i.collection_id);
    let back = it.collection_id;
    emit(None);
    toast::show(
        &format!("{} moved to {}", item_name(&it), collection_name(landed)),
        Some(Box::new(move || {
            if db("move the item back", |s| s.box_move(id as i64, back)).is_some() {
                emit(None);
            }
        })),
    );
}

/// A name for a collection: trimmed, one line, at most 40 characters; none when it is empty.
fn clean_name(name: &str) -> Option<String> {
    let n: String = name
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let n = clip(
        n.split_whitespace().collect::<Vec<_>>().join(" ").as_str(),
        40,
    );
    (!n.is_empty()).then_some(n)
}

/// A new collection; `item` (from the Move picker's "New collection…") goes into it.
pub fn create_collection(name: &str, item: Option<u32>) {
    let Some(name) = clean_name(name) else {
        return toast::show("A collection needs a name", None);
    };
    let Some(id) = db("create the collection", |s| s.collection_create(&name)) else {
        return;
    };
    match item {
        Some(i) => {
            if db("move the item", |s| s.box_move(i as i64, Some(id))).is_some() {
                eprintln!("[box] collection #{id} {name:?} created with item #{i}");
            }
        }
        None => eprintln!("[box] collection #{id} {name:?} created"),
    }
    emit(None);
}

pub fn rename_collection(id: u32, name: &str) {
    let Some(name) = clean_name(name) else {
        return toast::show("A collection needs a name", None);
    };
    if db("rename the collection", |s| {
        s.collection_rename(id as i64, &name)
    })
    .is_some()
    {
        emit(None);
    }
}

/// Delete a collection: its items go to Unsorted. The toast's Undo brings it back with them.
pub fn delete_collection(id: u32) {
    let Some((row, pos, ids)) =
        db("delete the collection", |s| s.collection_delete(id as i64)).flatten()
    else {
        return;
    };
    emit(None);
    let name = row.name.clone();
    toast::show(
        &format!("{name} deleted, its items are in Unsorted"),
        Some(Box::new(move || {
            if db("put the collection back", |s| {
                s.collection_restore(&row, pos, &ids)
            })
            .is_some()
            {
                emit(None);
            }
        })),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "rimba-box-{tag}-{}-{}",
            std::process::id(),
            random_hex()
        ));
        rimba_store::private_dir(&d).unwrap();
        d
    }

    #[test]
    fn only_names_we_make_are_valid() {
        for ok in ["0123456789abcdef01234567.png", "a-b_c.jpg", "x", "f.tar.gz"] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in [
            "",
            "..",
            "../x.png",
            "a/../b.png",
            "a..b",
            "/etc/passwd",
            "sub/file.png",
            "sub\\file.png",
            ".hidden",
            ".tmp-abc",
            "a b.png",
            "a\0b.png",
            "é.png",
            &"a".repeat(65),
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_stored_name_resolves_inside_the_folder_and_nothing_else_does() {
        let d = temp_dir("resolve");
        let (name, n) = write_new(&d, ".png", |f| f.write_all(b"abc").map(|_| 3)).unwrap();
        assert_eq!(n, 3);
        assert!(name.ends_with(".png") && valid_name(&name));
        assert_eq!(resolve_in(&d, &name), Some(d.join(&name)));
        // Not there, a path, a parent, a folder, a link out of the folder.
        assert_eq!(resolve_in(&d, "nope.png"), None);
        assert_eq!(resolve_in(&d, "../x"), None);
        assert_eq!(resolve_in(&d, &format!("{}/{name}", d.display())), None);
        std::fs::create_dir(d.join("sub")).unwrap();
        assert_eq!(resolve_in(&d, "sub"), None);
        let outside = temp_dir("outside");
        std::fs::write(outside.join("secret.txt"), "x").unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), d.join("link.txt")).unwrap();
        assert_eq!(
            resolve_in(&d, "link.txt"),
            None,
            "a symbolic link is not served"
        );
    }

    #[cfg(unix)]
    #[test]
    fn stored_files_are_private_and_written_whole() {
        use std::os::unix::fs::PermissionsExt;
        let d = temp_dir("mode");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&d), 0o700);
        let (name, _) = write_new(&d, "", |f| f.write_all(b"hello").map(|_| 5)).unwrap();
        assert_eq!(mode(&d.join(&name)), 0o600);
        assert_eq!(std::fs::read(d.join(&name)).unwrap(), b"hello");
        // A failed write leaves no file, no temporary one either.
        let before = std::fs::read_dir(&d).unwrap().count();
        let r = write_new(&d, ".bin", |_| Err(std::io::Error::other("disk full")));
        assert!(r.is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), before);
        // Two files never share a name.
        let (a, _) = write_new(&d, ".png", |_| Ok(0)).unwrap();
        let (b, _) = write_new(&d, ".png", |_| Ok(0)).unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn the_copy_stops_at_the_cap() {
        let data = vec![7u8; 1000];
        let mut out = Vec::new();
        assert_eq!(copy_capped(&mut &data[..], &mut out, 1000).unwrap(), 1000);
        assert_eq!(out.len(), 1000);
        let mut out = Vec::new();
        let e = copy_capped(&mut &data[..], &mut out, 999).unwrap_err();
        assert!(e.to_string().contains("size limit"));
    }

    #[test]
    fn extensions_are_kept_only_when_plain() {
        assert_eq!(extension_of("Report.PDF"), ".pdf");
        assert_eq!(extension_of("archive.tar.gz"), ".gz");
        assert_eq!(extension_of("noext"), "");
        assert_eq!(extension_of("x.a b"), "");
        assert_eq!(extension_of("x.waytoolongext"), "");
        assert_eq!(extension_of("evil./x"), "");
    }

    #[test]
    fn cleanup_removes_only_plain_files_nothing_points_to() {
        let d = temp_dir("clean");
        for n in ["keep1.png", "gone1.png", ".tmp-half"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        std::fs::create_dir(d.join("folder")).unwrap();
        let keep: HashSet<String> = ["keep1.png".to_string()].into();
        assert_eq!(cleanup_in(&d, &keep), 2);
        assert!(d.join("keep1.png").exists() && d.join("folder").exists());
        assert!(!d.join("gone1.png").exists() && !d.join(".tmp-half").exists());
        // An empty list is only ever passed when the database said so.
        assert_eq!(cleanup_in(&d, &HashSet::new()), 1);
    }

    #[test]
    fn a_picture_name_comes_from_the_address() {
        assert_eq!(file_name_in("https://a.test/x/cat.jpg?w=1"), "cat.jpg");
        assert_eq!(file_name_in("data:image/png;base64,AAAA"), "");
    }

    #[test]
    fn only_a_stored_file_that_is_not_runnable_is_opened() {
        let d = temp_dir("open");
        let (pdf, _) = write_new(&d, ".pdf", |f| f.write_all(b"x").map(|_| 1)).unwrap();
        let (desk, _) = write_new(&d, ".desktop", |f| f.write_all(b"x").map(|_| 1)).unwrap();
        let (sh, _) = write_new(&d, ".SH", |f| f.write_all(b"x").map(|_| 1)).unwrap();
        assert_eq!(openable_in(&d, &pdf), Some(d.join(&pdf)));
        assert_eq!(openable_in(&d, &desk), None);
        assert_eq!(openable_in(&d, &sh), None);
        // Not a name we made: a path, a parent, a file outside the folder.
        let outside = temp_dir("open-out");
        std::fs::write(outside.join("a.pdf"), "x").unwrap();
        assert_eq!(
            openable_in(&d, &format!("{}/a.pdf", outside.display())),
            None
        );
        assert_eq!(openable_in(&d, "../a.pdf"), None);
        assert_eq!(openable_in(&d, "missing.pdf"), None);
    }

    #[test]
    fn a_pictures_size_is_read_from_its_first_bytes() {
        // PNG: signature, IHDR with 320 x 200.
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&320u32.to_be_bytes());
        png.extend_from_slice(&200u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0]);
        assert_eq!(image_size_of(&png), Some((320, 200)));
        // JPEG: an APP0 segment first, then SOF0 with 640 x 480.
        let jpg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x4A, 0x46, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01,
            0xE0, 0x02, 0x80, 0x03, 0x01, 0x22, 0x00,
        ];
        assert_eq!(image_size_of(&jpg), Some((640, 480)));
        assert_eq!(image_size_of(b"not a picture at all, really"), None);
        assert_eq!(image_size_of(&[]), None);
        // A truncated JPEG ends without a size, and without a panic.
        assert_eq!(image_size_of(&jpg[..12]), None);
    }

    #[test]
    fn collection_names_are_one_short_line() {
        assert_eq!(
            clean_name("  Work \n trips "),
            Some("Work trips".to_string())
        );
        assert_eq!(clean_name("   \t "), None);
        assert_eq!(clean_name(&"x".repeat(80)).unwrap().chars().count(), 40);
    }
}

#[cfg(test)]
mod picture_tests {
    use super::page_picture;

    #[test]
    fn reads_og_image() {
        let h = r#"<head><meta property="og:image" content="https://i.redd.it/a.jpg?x=1&amp;y=2"></head>"#;
        assert_eq!(
            page_picture(h, "https://www.reddit.com/r/x").as_deref(),
            Some("https://i.redd.it/a.jpg?x=1&y=2")
        );
        let h = "<meta content='/img/p.png' name='twitter:image'>";
        assert_eq!(
            page_picture(h, "https://e.com/a/b").as_deref(),
            Some("https://e.com/img/p.png")
        );
        let h = r#"<meta property="og:image" content="//cdn.e.com/p.png">"#;
        assert_eq!(
            page_picture(h, "https://e.com/").as_deref(),
            Some("https://cdn.e.com/p.png")
        );
        assert_eq!(
            page_picture("<meta name=description content=x>", "https://e.com/"),
            None
        );
    }
}

#[cfg(test)]
mod thumbnail_tests {
    use super::known_thumbnail;

    #[test]
    fn youtube_addresses_give_their_thumbnail() {
        let t = |u| known_thumbnail(u);
        assert_eq!(
            t("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1s").as_deref(),
            Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg")
        );
        assert_eq!(
            t("https://youtu.be/dQw4w9WgXcQ?si=x").as_deref(),
            Some("https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg")
        );
        assert_eq!(
            t("https://m.youtube.com/shorts/abcDEF12345").as_deref(),
            Some("https://i.ytimg.com/vi/abcDEF12345/hqdefault.jpg")
        );
        assert_eq!(
            t("https://www.youtube.com/live/abcDEF12345?feature=x").as_deref(),
            Some("https://i.ytimg.com/vi/abcDEF12345/hqdefault.jpg")
        );
        assert_eq!(t("https://www.youtube.com/").as_deref(), None);
        assert_eq!(
            t("https://example.com/watch?v=dQw4w9WgXcQ").as_deref(),
            None
        );
        assert_eq!(
            t("https://www.youtube.com/watch?v=../../x").as_deref(),
            None
        );
    }
}
