//! The page's right-click menu, drawn by Rimba (route `#menu`, an off-screen panel embedded in
//! the window like the command bar). Chromium's own menu has no window to appear in, and would
//! offer things Rimba cannot do.
//!
//! A right-click on a page reaches `run_context_menu` (a page that handles `contextmenu` itself
//! never gets here, so it keeps its own menu). The click's details and the items Chromium put in
//! its model are kept with the callback; the panel shows the menu at the pointer, inside the
//! window. A choice either runs Chromium's command through the callback (copy, paste, save as,
//! print, view source, inspect, spelling: the model has them) or cancels the callback and does a
//! Rimba thing (open in a new tab, Save to Box, search, screenshot). Esc, a click outside, the
//! wheel on the page, a tab switch and a window move or resize close it.

use std::cell::{Cell, RefCell};
use std::time::Instant;

use cef::*;

use crate::messages::{self, Empty, MenuItem, MenuOpen};
use crate::panel::{self, Kind};
use crate::platform::WindowId;
use crate::{box_store, flyer, tabs, views};

// Chromium's command ids (cef_command_ids.h, CEF 156).
const IDC_BACK: i32 = 33000;
const IDC_FORWARD: i32 = 33001;
const IDC_RELOAD: i32 = 33002;
const IDC_PRINT: i32 = 35003;
const IDC_SPELLCHECK_SUGGESTION_0: i32 = 41000;
const IDC_SPELLCHECK_SUGGESTION_LAST: i32 = 41004;
const IDC_SPELLCHECK_ADD_TO_DICTIONARY: i32 = 41110;
const IDC_CONTENT_CONTEXT_COPYLINKLOCATION: i32 = 50104;
const IDC_CONTENT_CONTEXT_SAVEIMAGEAS: i32 = 50120;
const IDC_CONTENT_CONTEXT_COPYIMAGELOCATION: i32 = 50121;
const IDC_CONTENT_CONTEXT_COPYIMAGE: i32 = 50122;
const IDC_CONTENT_CONTEXT_COPY: i32 = 50150;
const IDC_CONTENT_CONTEXT_CUT: i32 = 50151;
const IDC_CONTENT_CONTEXT_PASTE: i32 = 50152;
const IDC_CONTENT_CONTEXT_SELECTALL: i32 = 50156;
const IDC_CONTENT_CONTEXT_TRANSLATE: i32 = 50161;
const IDC_CONTENT_CONTEXT_INSPECTELEMENT: i32 = 50162;

/// What the page's wheel listener reports while the menu is open (the menu closes).
pub const MSG_WHEEL: &str = "__rimba:menuwheel__";

/// How long to wait for the page's size before showing the menu at an estimated one.
const SHOW_FALLBACK_MS: i64 = 60;
/// Space kept between the menu and the window's edges.
const EDGE: i32 = 4;

/// The open menu: what was clicked and how to finish Chromium's request.
struct Open {
    seq: u32,
    callback: RunContextMenuCallback,
    tab: u32,
    /// The click, in screen pixels (the throw into the Shelf starts here), and in the page's own
    /// coordinates (Inspect).
    at: (i32, i32),
    page_at: (i32, i32),
    /// The page itself: address, title, failed.
    page: Option<(String, String, bool)>,
    link: String,
    link_title: String,
    src: String,
    selection: String,
    /// The command ids Chromium's model has, and the spelling suggestions' labels.
    model: Vec<i32>,
    /// The window's bounds when it opened: a move or resize closes it.
    bounds: (i32, i32, i32, i32),
    /// Estimated size, for the fallback; the page's reported one replaces it.
    size: (i32, i32),
    shown: bool,
    started: Instant,
}

thread_local! {
    static OPEN: RefCell<Option<Open>> = const { RefCell::new(None) };
    static SEQ: Cell<u32> = const { Cell::new(0) };
    /// The screenshot's DevTools observer, kept until its answer comes.
    static SHOT: RefCell<Option<Registration>> = const { RefCell::new(None) };
}

fn debug() -> bool {
    std::env::var_os("RIMBA_DEBUG").is_some()
}

fn text(s: CefStringUserfree) -> String {
    CefString::from(&s).to_string()
}

fn item(id: &str, label: &str, keys: &str, enabled: bool) -> MenuItem {
    MenuItem {
        id: id.into(),
        label: label.into(),
        keys: keys.into(),
        enabled,
        copy: String::new(),
    }
}

/// An item whose text the menu page copies itself.
fn copier(id: &str, label: &str, text: &str) -> MenuItem {
    MenuItem {
        copy: text.into(),
        ..item(id, label, "", true)
    }
}

/// `text` cut to `max` characters with an ellipsis, on one line.
fn short(text: &str, max: usize) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        one
    } else {
        format!("{}…", one.chars().take(max).collect::<String>().trim_end())
    }
}

/// Whether an address can be opened in a tab or saved: the web only.
fn web(url: &str) -> bool {
    let u = url.to_ascii_lowercase();
    (u.starts_with("https://") || u.starts_with("http://")) && url.len() <= box_store::MAX_URL
}

/// A right-click on tab `tab`'s page (`run_context_menu`). Returns false to let Chromium show
/// nothing of its own either way: Rimba's menu is the only one.
pub fn run(
    tab: u32,
    browser: &Browser,
    params: &ContextMenuParams,
    model: &MenuModel,
    callback: &RunContextMenuCallback,
) {
    let started = Instant::now();
    // A menu still open (a second right-click) goes first.
    close();
    let ids: Vec<i32> = (0..model.count()).map(|i| model.command_id_at(i)).collect();
    if debug() {
        let labels: Vec<String> = (0..model.count())
            .map(|i| format!("{}={}", model.command_id_at(i), text(model.label_at(i))))
            .collect();
        eprintln!(
            "[menu] right-click type={:#x} link={:.60} src={:.60} editable={} model: {}",
            params.type_flags().as_ref().0,
            text(params.link_url()),
            text(params.source_url()),
            params.is_editable(),
            labels.join(", ")
        );
    }
    let link = text(params.link_url());
    let image = params.media_type() == ContextMenuMediaType::IMAGE;
    let src = if image {
        text(params.source_url())
    } else {
        String::new()
    };
    let selection = text(params.selection_text());
    let editable = params.is_editable() == 1;
    let edit = params.edit_state_flags().as_ref().0;
    let has = |id: i32| ids.contains(&id);

    let mut groups: Vec<Vec<MenuItem>> = Vec::new();
    if editable {
        let mut spell: Vec<MenuItem> = ids
            .iter()
            .filter(|id| {
                (IDC_SPELLCHECK_SUGGESTION_0..=IDC_SPELLCHECK_SUGGESTION_LAST).contains(id)
            })
            .map(|id| item(&format!("spell:{id}"), &text(model.label(*id)), "", true))
            .collect();
        if !spell.is_empty() && has(IDC_SPELLCHECK_ADD_TO_DICTIONARY) {
            spell.push(item("adddict", "Add to dictionary", "", true));
        }
        if !spell.is_empty() {
            groups.push(spell);
        }
        // cef_context_menu_edit_state_flags_t: 1<<2 cut, 1<<3 copy, 1<<4 paste, 1<<6 select all.
        groups.push(vec![
            item("cut", "Cut", "Ctrl+X", edit & (1 << 2) != 0),
            item("copy", "Copy", "Ctrl+C", edit & (1 << 3) != 0),
            item("paste", "Paste", "Ctrl+V", edit & (1 << 4) != 0),
            item("selectall", "Select all", "Ctrl+A", edit & (1 << 6) != 0),
        ]);
    }
    if web(&link) {
        groups.push(vec![
            item("link.tab", "Open link in new tab", "", true),
            copier("link.copy", "Copy link address", &link),
            item("link.box", "Save link to Box", "", true),
        ]);
    }
    if image && !src.is_empty() {
        let mut g = Vec::new();
        if web(&src) {
            g.push(item("image.tab", "Open image in new tab", "", true));
        }
        g.push(item(
            "image.copy",
            "Copy image",
            "",
            has(IDC_CONTENT_CONTEXT_COPYIMAGE),
        ));
        g.push(copier("image.copyurl", "Copy image address", &src));
        g.push(item("image.box", "Save image to Box", "", true));
        g.push(item(
            "image.saveas",
            "Save image as…",
            "",
            has(IDC_CONTENT_CONTEXT_SAVEIMAGEAS),
        ));
        groups.push(g);
    }
    if !editable && !selection.trim().is_empty() {
        let engine = crate::settingsview::engine_name();
        groups.push(vec![
            item("copy", "Copy", "Ctrl+C", true),
            item(
                "search",
                &format!("Search {engine} for “{}”", short(&selection, 24)),
                "",
                true,
            ),
            item("text.box", "Save text to Box", "", true),
        ]);
    }
    // Save page as and a screenshot to a file ask in the desktop's dialog (`file_chooser.rs`).
    let mut page = vec![
        item("saveas", "Save page as…", "", true),
        item("print", "Print…", "Ctrl+P", true),
        item("screenshot", "Screenshot to Box", "", true),
        item("screenshot.file", "Screenshot to a file…", "", true),
    ];
    // Translate only where Chromium offers it (its model has the item).
    if has(IDC_CONTENT_CONTEXT_TRANSLATE) {
        page.push(item(
            "translate",
            &text(model.label(IDC_CONTENT_CONTEXT_TRANSLATE)),
            "",
            true,
        ));
    }
    page.push(item("source", "View page source", "", true));
    page.push(item("inspect", "Inspect", "Ctrl+Shift+I", true));
    groups.push(page);

    let (back, forward) = (browser.can_go_back() == 1, browser.can_go_forward() == 1);
    let row = vec![
        item("back", "Back", "Alt+Left", back),
        item("forward", "Forward", "Alt+Right", forward),
        item("reload", "Reload", "Ctrl+R", true),
        item("page.box", "Save page to Box", "Ctrl+D", true),
    ];

    // Where the click was on screen: the page's place in the window plus the click in it.
    let card = views::card_window_rect();
    let scale = display_get_nearest_point(
        Some(&Point {
            x: card.x,
            y: card.y,
        }),
        1,
    )
    .map(|d| d.device_scale_factor())
    .filter(|s| *s >= 1.0)
    .unwrap_or(1.0);
    let page_at = (params.xcoord(), params.ycoord());
    // In split view the click is in one pane's page: its own place, not the first pane's.
    let (ox, oy) = views::pane_offset(browser.host().map_or(0, |h| h.xid()));
    let at = (
        card.x + ox + (page_at.0 as f32 * scale).round() as i32,
        card.y + oy + (page_at.1 as f32 * scale).round() as i32,
    );
    let rows: i32 = groups.iter().map(|g| g.len() as i32).sum();
    let size = (264, 8 + 44 + 9 * groups.len() as i32 + 34 * rows);
    let b = views::window_rect();
    let seq = SEQ.with(|s| {
        s.set(s.get().wrapping_add(1));
        s.get()
    });
    OPEN.with(|o| {
        *o.borrow_mut() = Some(Open {
            seq,
            callback: callback.clone(),
            tab,
            at,
            page_at,
            page: tabs::page_state(tab),
            link,
            link_title: text(params.title_text()),
            src,
            selection,
            model: ids,
            bounds: (b.x, b.y, b.width, b.height),
            size,
            shown: false,
            started,
        })
    });
    // The wheel on the page closes the menu (the page has the pointer, the menu the keyboard).
    if let Some(f) = browser.main_frame() {
        let js = format!(
            "addEventListener('wheel',()=>console.debug('{MSG_WHEEL}'),{{capture:true,once:true,passive:true}})"
        );
        f.execute_java_script(Some(&CefString::from(js.as_str())), None, 0);
    }
    panel::prepare(Kind::Menu);
    panel::wake(Kind::Menu);
    panel::emit(
        Kind::Menu,
        "menu.open",
        &messages::to_json(&MenuOpen { seq, row, groups }),
    );
    crate::bridge::post_ui_delayed(SHOW_FALLBACK_MS, move || show(seq, None));
}

/// The menu page reported its size (CSS pixels) for menu `seq`.
pub fn size(seq: u32, w: i32, h: i32) {
    show(seq, Some((w, h)));
}

/// Show menu `seq` at the pointer, at `size` or its estimate, kept inside the window: it opens
/// to the right of and below the pointer, and to its left or above it where there is no room.
fn show(seq: u32, size: Option<(i32, i32)>) {
    let st = OPEN.with(|o| {
        let mut o = o.borrow_mut();
        let m = o.as_mut().filter(|m| m.seq == seq)?;
        if let Some(s) = size {
            m.size = s;
        }
        // Already on screen: only a new size moves it.
        if m.shown && size.is_none() {
            return None;
        }
        m.shown = true;
        Some((m.at, m.size, m.started))
    });
    let Some((at, (w, h), started)) = st else {
        return;
    };
    let Some((parent, b)) = views::menu_host() else {
        return close();
    };
    let scale = display_get_nearest_point(Some(&Point { x: at.0, y: at.1 }), 1)
        .map(|d| d.device_scale_factor())
        .filter(|s| *s >= 1.0)
        .unwrap_or(1.0);
    let (w, h) = (
        (w as f32 * scale).round() as i32,
        (h as f32 * scale).round() as i32,
    );
    let rect = place(at, (w, h), (b.x, b.y, b.width, b.height));
    if panel::rect(Kind::Menu).is_some() {
        panel::place(Kind::Menu, rect, (b.x, b.y, b.width, b.height));
        return;
    }
    if !panel::show(Kind::Menu, rect, parent, (b.x, b.y, b.width, b.height)) {
        return close();
    }
    panel::raise(Kind::Menu);
    panel::when_mapped(Kind::Menu, move || {
        if debug() {
            eprintln!(
                "[menu] on screen {} ms after the right-click",
                started.elapsed().as_millis()
            );
        }
        panel::focus(Kind::Menu);
    });
}

/// The menu's rectangle for a click at `at` in window bounds `b` (all screen pixels).
fn place(at: (i32, i32), (w, h): (i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    let (bx, by, bw, bh) = b;
    let (edge, gap) = (views::px(EDGE), views::px(2));
    let (w, h) = (w.min(bw - 2 * edge).max(1), h.min(bh - 2 * edge).max(1));
    let mut x = at.0 + gap;
    if x + w > bx + bw - edge {
        x = at.0 - gap - w;
    }
    let mut y = at.1 + gap;
    if y + h > by + bh - edge {
        y = at.1 - gap - h;
    }
    let x = x.clamp(bx + edge, bx + bw - edge - w);
    let y = y.clamp(by + edge, by + bh - edge - h);
    (x, y, w, h)
}

/// Close the menu without a choice: Chromium's request is cancelled.
pub fn close() {
    let Some(m) = OPEN.with(|o| o.borrow_mut().take()) else {
        return;
    };
    m.callback.cancel();
    panel::hide(Kind::Menu);
    panel::emit(Kind::Menu, "menu.closed", &messages::to_json(&Empty {}));
}

/// The window moved or changed size: an open menu closes.
pub fn window_changed(b: (i32, i32, i32, i32)) {
    let moved = OPEN.with(|o| o.borrow().as_ref().is_some_and(|m| m.bounds != b));
    if moved {
        close();
    }
}

/// The wheel turned on tab `tab`'s page.
pub fn wheel(tab: u32) {
    if OPEN.with(|o| o.borrow().as_ref().is_some_and(|m| m.tab == tab)) {
        close();
    }
}

/// An item of menu `seq` was chosen. `copied`: the menu page put the item's text on the
/// clipboard itself (Copy link address), so Chromium's copy (and its bubble) is not needed.
pub fn pick(seq: u32, id: &str, copied: bool) {
    let Some(m) = OPEN.with(|o| {
        let mut o = o.borrow_mut();
        if o.as_ref().is_some_and(|m| m.seq == seq) {
            o.take()
        } else {
            None
        }
    }) else {
        return;
    };
    panel::hide(Kind::Menu);
    panel::emit(Kind::Menu, "menu.closed", &messages::to_json(&Empty {}));
    // The keyboard goes back to the page before Chromium's command runs (paste, select all
    // act on the page's focused field).
    views::focus_page();
    if debug() {
        eprintln!("[menu] pick {id}");
    }
    let has = |c: i32| m.model.contains(&c);
    if copied && matches!(id, "link.copy" | "image.copyurl") {
        m.callback.cancel();
        let what = if id == "link.copy" {
            "Link copied"
        } else {
            "Image address copied"
        };
        crate::toast::show(what, None);
        return;
    }
    // Chromium's own command, through the callback, where its model has it.
    let chromium = match id {
        "cut" => Some(IDC_CONTENT_CONTEXT_CUT),
        "copy" => Some(IDC_CONTENT_CONTEXT_COPY),
        "paste" => Some(IDC_CONTENT_CONTEXT_PASTE),
        "selectall" => Some(IDC_CONTENT_CONTEXT_SELECTALL),
        "adddict" => Some(IDC_SPELLCHECK_ADD_TO_DICTIONARY),
        "link.copy" => Some(IDC_CONTENT_CONTEXT_COPYLINKLOCATION),
        "image.copy" => Some(IDC_CONTENT_CONTEXT_COPYIMAGE),
        "image.copyurl" => Some(IDC_CONTENT_CONTEXT_COPYIMAGELOCATION),
        "translate" => Some(IDC_CONTENT_CONTEXT_TRANSLATE),
        "print" => Some(IDC_PRINT),
        "image.saveas" => Some(IDC_CONTENT_CONTEXT_SAVEIMAGEAS),
        "inspect" => Some(IDC_CONTENT_CONTEXT_INSPECTELEMENT),
        "back" => Some(IDC_BACK),
        "forward" => Some(IDC_FORWARD),
        "reload" => Some(IDC_RELOAD),
        s => s
            .strip_prefix("spell:")
            .and_then(|n| n.parse().ok())
            .filter(|n| (IDC_SPELLCHECK_SUGGESTION_0..=IDC_SPELLCHECK_SUGGESTION_LAST).contains(n)),
    };
    if let Some(c) = chromium.filter(|c| has(*c)) {
        if c == IDC_CONTENT_CONTEXT_SAVEIMAGEAS {
            crate::downloads::ask_next();
        }
        m.callback.cont(c, EventFlags::default());
        return;
    }
    m.callback.cancel();
    let after = Some(m.tab);
    match id {
        // Not in Chromium's model for this click (a link, a picture, a selection): the same
        // command through the browser.
        "back" => tabs::with_tab_browser(m.tab, |b| b.go_back()),
        "forward" => tabs::with_tab_browser(m.tab, |b| b.go_forward()),
        "reload" => tabs::with_tab_browser(m.tab, |b| b.reload()),
        // Chromium's View source opens a tab of a Chrome window Rimba does not have: the source
        // opens as a Rimba tab, next to the page.
        "source" => {
            let url = tabs::page_state(m.tab).map(|p| p.0).unwrap_or_default();
            if web(&url) || url.starts_with("file:") {
                tabs::open(&format!("view-source:{url}"), true, after);
            }
        }
        "print" => tabs::with_tab_browser(m.tab, |b| {
            if let Some(h) = b.host() {
                h.execute_chrome_command(IDC_PRINT, WindowOpenDisposition::CURRENT_TAB);
            }
        }),
        "inspect" => tabs::with_tab_browser(m.tab, |b| {
            if let Some(h) = b.host() {
                let p = Point {
                    x: m.page_at.0,
                    y: m.page_at.1,
                };
                h.show_dev_tools(None, None, None, Some(&p));
            }
        }),
        "link.tab" if web(&m.link) => {
            tabs::open(&m.link, false, after);
        }
        "image.tab" if web(&m.src) => {
            tabs::open(&m.src, false, after);
        }
        "search" => {
            let t = m.selection.trim();
            let q = CefString::from(&uriencode(Some(&CefString::from(t)), 0)).to_string();
            tabs::open(&crate::settingsview::search_url(&q), true, after);
        }
        "link.box" => {
            flyer::set_origin(m.at.0, m.at.1);
            box_store::save_link(&m.link, &m.link_title);
        }
        "image.box" => {
            flyer::set_origin(m.at.0, m.at.1);
            box_store::save_image(m.tab, &m.src, "");
        }
        "text.box" => {
            flyer::set_origin(m.at.0, m.at.1);
            box_store::save_quote(&m.selection);
        }
        "page.box" => {
            flyer::set_origin(m.at.0, m.at.1);
            box_store::save_menu_page(m.tab, m.page);
        }
        "screenshot" => capture(m.tab, m.at, Capture::ShotToBox),
        "screenshot.file" => capture(m.tab, m.at, Capture::ShotToFile),
        "saveas" => capture(m.tab, m.at, Capture::Page),
        other => eprintln!("[menu] not available here: {other}"),
    }
}

// ------------------------------------------------------------------ screenshot, page as a file

/// What a DevTools capture of the page is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capture {
    /// A screenshot into the Box, thrown from the click.
    ShotToBox,
    /// A screenshot to the file the person chooses.
    ShotToFile,
    /// Save page as: the page as one MHTML file ("Webpage, single file"). Chromium's own Save as
    /// stops the browser (a CHECK in `SavePackage::Init`) when CEF answers its file dialog.
    Page,
}

/// The id of the last capture's DevTools call: CEF wants a new one for every call.
static CAPTURE_ID: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0x5a17_0000);

/// Capture tab `tab`'s page with DevTools (`Page.captureScreenshot`, `Page.captureSnapshot`).
fn capture(tab: u32, at: (i32, i32), what: Capture) {
    let mut sent = false;
    tabs::with_tab_browser(tab, |b| {
        let Some(h) = b.host() else { return };
        let id = CAPTURE_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let mut obs = CaptureObserver::new(tab, at, what, id);
        let reg = h.add_dev_tools_message_observer(Some(&mut obs));
        SHOT.with(|s| *s.borrow_mut() = reg);
        let mut params = dictionary_value_create();
        let (method, format) = if what == Capture::Page {
            ("Page.captureSnapshot", "mhtml")
        } else {
            ("Page.captureScreenshot", "png")
        };
        if let Some(p) = params.as_mut() {
            p.set_string(
                Some(&CefString::from("format")),
                Some(&CefString::from(format)),
            );
        }
        sent =
            h.execute_dev_tools_method(id, Some(&CefString::from(method)), params.as_mut()) == id;
    });
    if !sent {
        SHOT.with(|s| s.borrow_mut().take());
        captured(tab, at, what, None);
    }
}

wrap_dev_tools_message_observer! {
    struct CaptureObserver {
        tab: u32,
        at: (i32, i32),
        what: Capture,
        id: i32,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            _browser: Option<&mut Browser>,
            message_id: i32,
            success: i32,
            result: Option<&[u8]>,
        ) {
            if message_id != self.id {
                return;
            }
            let data = (success == 1)
                .then(|| result.and_then(|r| serde_json::from_slice::<serde_json::Value>(r).ok()))
                .flatten()
                .and_then(|v| v.get("data").and_then(|d| d.as_str()).map(str::to_string));
            // A screenshot comes base64-encoded, the page's MHTML as text.
            let bytes = match self.what {
                Capture::Page => data.map(String::into_bytes),
                _ => data.as_deref().and_then(base64_decode),
            };
            let (tab, at, what) = (self.tab, self.at, self.what);
            crate::bridge::post_ui(move || {
                SHOT.with(|s| s.borrow_mut().take());
                captured(tab, at, what, bytes);
            });
        }
    }
}

fn captured(tab: u32, at: (i32, i32), what: Capture, bytes: Option<Vec<u8>>) {
    match (what, bytes) {
        (Capture::ShotToBox, Some(png)) => {
            flyer::set_origin(at.0, at.1);
            box_store::save_screenshot(tab, png);
        }
        (Capture::ShotToFile, Some(png)) => to_file(tab, png, "Screenshot of ", "png"),
        (Capture::Page, Some(mhtml)) => to_file(tab, mhtml, "", "mhtml"),
        (Capture::Page, None) => crate::toast::show("Could not save the page", None),
        (_, None) => box_store::screenshot_failed(),
    }
}

/// Ask where `bytes` go (named after the page, `.ext`) and write them there.
fn to_file(tab: u32, bytes: Vec<u8>, prefix: &str, ext: &str) {
    let title = tabs::page_state(tab).map(|p| p.1).unwrap_or_default();
    let clean: String = title
        .chars()
        .map(|c| if c == '/' || c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let name: String = format!("{prefix}{}", if clean.is_empty() { "page" } else { &clean })
        .chars()
        .take(120)
        .collect();
    let page = ext == "mhtml";
    let ask = crate::file_chooser::Ask {
        mode: crate::file_chooser::Mode::Save,
        title: if page {
            "Save page as"
        } else {
            "Save screenshot"
        }
        .into(),
        default: format!("{name}.{ext}"),
        accept: vec![format!(".{ext}")],
    };
    crate::file_chooser::ask(ask, move |paths| {
        let Some(path) = paths.and_then(|p| p.into_iter().next()) else {
            return;
        };
        let (ok, failed) = if page {
            ("Page saved", "Could not save the page")
        } else {
            ("Screenshot saved", "Could not save the screenshot")
        };
        match std::fs::write(&path, &bytes) {
            Ok(()) => crate::toast::show(ok, None),
            Err(e) => {
                eprintln!("[menu] not written to {}: {e}", path.display());
                crate::toast::show(failed, None);
            }
        }
    });
}

/// Standard base64 (DevTools' `data`), or None when it is not.
fn base64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b'\n' | b'\r' => continue,
            _ => return None,
        } as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::{base64_decode, place, short};

    #[test]
    fn the_menu_stays_inside_the_window() {
        let b = (100, 50, 800, 600);
        // Room to the right and below: just past the pointer.
        assert_eq!(place((300, 200), (260, 300), b), (302, 202, 260, 300));
        // Near the right edge: to the left of the pointer.
        assert_eq!(place((850, 200), (260, 300), b), (588, 202, 260, 300));
        // Near the bottom: above the pointer.
        assert_eq!(place((300, 600), (260, 300), b), (302, 298, 260, 300));
        // Taller than the room above and below: inside the window anyway.
        let r = place((300, 300), (260, 560), b);
        assert!(r.1 >= 54 && r.1 + r.3 <= 646, "{r:?}");
        // Bigger than the window: cut to it.
        let r = place((120, 60), (2000, 2000), b);
        assert_eq!(r, (104, 54, 792, 592));
    }

    #[test]
    fn base64_and_labels() {
        assert_eq!(base64_decode("aGVsbG8=").as_deref(), Some(&b"hello"[..]));
        assert_eq!(
            base64_decode("iVBORw0KGgo").as_deref(),
            Some(&[0x89, b'P', b'N', b'G', 13, 10, 26, 10][..])
        );
        assert_eq!(base64_decode("not base64!"), None);
        assert_eq!(short("a  b\nc", 24), "a b c");
        assert_eq!(short("abcdefghij", 4), "abcd…");
    }
}
