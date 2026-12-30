//! Right-edge drop zone logic: show the zone when a drag reaches the page, and hand what the
//! zone receives to the Box (`box_store.rs`): a picture, a link, text as a quote, or files.

use cef::*;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MSG_DRAG_START: &str = "__rimba:dragstart__";
pub const MSG_DRAG_EXTERNAL: &str = "__rimba:dragexternal__";
pub const MSG_DRAG_END: &str = "__rimba:dragend__";

/// How long the zone stays after a drop so the catch (a squash and a ring pulse) plays out.
const CATCH_MS: i64 = 520;

/// Injected into every page when it starts loading.
///
/// Workaround (see 03-impl.md): CEF's `DragHandler::on_drag_enter` only fires for drags that
/// come *into* the browser (a desktop file), not for a drag that starts inside the page.
/// So the page reports its own drags through `console.debug`, which the display handler
/// receives in the browser process; a page's CSP cannot block that channel. A page can
/// spoof the message, and the only effect is that the drop zone shows.
pub const DRAG_SCRIPT: &str = r#"(()=>{
  if (window.__rimbaDrag) return; window.__rimbaDrag = 1;
  const d = document;
  let own = false;
  // The link being dragged, as the page has it: Chromium can hand the zone about:blank#blocked
  // in its place (seen on Reddit), and Rust then saves this address instead.
  const linkOf = e => { for (const n of (e.composedPath ? e.composedPath() : [])) { if (n && n.href && typeof n.href === 'string') return n.href; } return ''; };
  // The picture shown with the dragged link (a post's image or video poster), for a site like
  // Reddit that gives Rimba's own request no og:image: the largest one in the nearest block
  // around the link that has one, never climbing past a screen-high block.
  const picOf = e => {
    let n = e.composedPath ? e.composedPath()[0] : e.target;
    for (let i = 0; n && i < 10; i++) {
      if (n.nodeType === 1) {
        if (n === d.body || n === d.documentElement || n.getBoundingClientRect().height > innerHeight * 1.2) break;
        let best = '', area = 0;
        for (const m of n.querySelectorAll('img,[poster]')) {
          const r = m.getBoundingClientRect(), a = r.width * r.height;
          const src = m.tagName === 'IMG' ? (m.currentSrc || m.src) : new URL(m.getAttribute('poster'), location.href).href;
          if (r.width >= 100 && r.height >= 60 && a > area && /^https?:/.test(src)) { best = src; area = a; }
        }
        if (best) return best;
      }
      n = n.parentNode || n.host;
    }
    return '';
  };
  // A picture under a cover of its own size (Pinterest puts a hover layer over a pin, and a canvas
  // over a collage): the press lands on the cover, which cannot be dragged, though the page lets the picture be. For
  // this one press the cover can be, and it carries the picture. Not where the page has a use for
  // the press: another cursor (a cropper, a map), a control, text, or a press it takes itself.
  let lift = null;
  const drop1 = () => { if (lift) { lift.el.removeAttribute('draggable'); lift = null; } };
  // Text under the pointer that could be selected (over a link's or button's cursor it cannot).
  const onText = (t, x, y) => {
    if (/^(pointer|zoom-in)$/.test(getComputedStyle(t).cursor)) return false;
    const w = d.createTreeWalker(t, NodeFilter.SHOW_TEXT), g = d.createRange();
    for (let i = 0; i < 200 && w.nextNode(); i++) {
      if (!w.currentNode.data.trim()) continue;
      g.selectNodeContents(w.currentNode);
      for (const b of g.getClientRects()) if (x >= b.left && x <= b.right && y >= b.top && y <= b.bottom) return true;
    }
    return false;
  };
  const covered = e => {
    const t = e.composedPath ? e.composedPath()[0] : e.target;
    if (!t || !/^(CANVAS|DIV|SPAN)$/.test(t.tagName) || t.hasAttribute('draggable') || t.isContentEditable || onText(t, e.clientX, e.clientY)) return null;
    if (t.closest('a[href],button,[draggable="true"],[role="slider"]')) return null;
    if (!/^(auto|default|pointer|zoom-in)$/.test(getComputedStyle(t).cursor)) return null;
    const c = t.getBoundingClientRect();
    for (const m of t.getRootNode().elementsFromPoint(e.clientX, e.clientY)) {
      if (m === t) continue;
      if (m.tagName === 'IMG') {
        const b = m.getBoundingClientRect(), src = m.currentSrc || m.src;
        const fits = c.width <= b.width * 1.15 && c.height <= b.height * 1.15;
        return fits && b.width >= 100 && b.height >= 60 && m.draggable && getComputedStyle(m).webkitUserDrag !== 'none' && /^(https?|data|blob):/.test(src) ? { el: t, img: m, src } : null;
      }
      if (!/^(CANVAS|DIV|SPAN)$/.test(m.tagName) || onText(m, e.clientX, e.clientY)) return null;
    }
    return null;
  };
  window.addEventListener('mousedown', e => {
    drop1();
    if (e.button || e.ctrlKey || e.shiftKey || e.altKey || e.metaKey) return;
    try { lift = covered(e); } catch (x) {}
    if (lift) lift.el.setAttribute('draggable', 'true');
  }, true);
  for (const t of ['mouseup', 'dragend']) window.addEventListener(t, drop1, true);
  const carry = e => {
    const dt = e.dataTransfer, i = d.createElement('img');
    i.src = lift.src; i.alt = lift.img.alt || '';
    dt.effectAllowed = 'copy';
    dt.setData('text/uri-list', lift.src);
    dt.setData('text/html', i.outerHTML);
    // A small copy at the pointer, as Chromium makes of a picture: the whole one hid the zone.
    const b = lift.img.getBoundingClientRect(), k = Math.min(1, 160 / Math.max(b.width, b.height));
    const c = lift.img.cloneNode(), w = b.width * k, v = b.height * k;
    c.removeAttribute('class'); c.removeAttribute('id'); c.removeAttribute('srcset'); c.removeAttribute('loading'); c.src = lift.src;
    c.style.cssText = 'all:initial;position:fixed;left:-400px;top:0;width:' + w + 'px;height:' + v + 'px;object-fit:cover;opacity:1';
    d.body.append(c);
    dt.setDragImage(c, (e.clientX - b.left) * k, (e.clientY - b.top) * k);
    setTimeout(() => c.remove(), 0);
  };
  d.addEventListener('dragstart', e => { own = true; try { if (lift && e.composedPath()[0] === lift.el) carry(e); } catch (x) {} let u = '', p = ''; try { u = linkOf(e); if (u) p = picOf(e); } catch (x) {} console.debug('__rimba:dragstart__' + (u ? ' ' + u + (p ? '\t' + p : '') : '')); }, true);
  d.addEventListener('dragenter', e => { const t = e.dataTransfer && e.dataTransfer.types; if (t && Array.prototype.indexOf.call(t, 'Files') >= 0) console.debug('__rimba:dragexternal__'); }, true);
  d.addEventListener('dragend', () => { own = false; console.debug('__rimba:dragend__'); }, true);
  d.addEventListener('drop', () => console.debug('__rimba:dragend__'), true);
  // A drag from the page itself, over a part of the page that takes nothing: the cursor shows
  // a copy, not "blocked" (it is on its way to the Save zone). Last, after the page's own
  // handlers: a page that handles the drag itself is left alone.
  const editable = t => t && (t.isContentEditable || /^(INPUT|TEXTAREA)$/.test(t.tagName));
  const effect = dt => { const a = dt.effectAllowed; return /copy|all|uninitialized/i.test(a) ? 'copy' : /link/i.test(a) ? 'link' : 'move'; };
  window.addEventListener('dragover', e => {
    const dt = e.dataTransfer;
    if (e.defaultPrevented || !dt || editable(e.target)) return;
    // Any drag but files from the desktop (those keep the page's own handling): the drag may
    // have started in a frame or a part of the page that hides its dragstart.
    if (!own && Array.prototype.indexOf.call(dt.types, 'Files') >= 0) return;
    e.preventDefault();
    e.dataTransfer.dropEffect = effect(e.dataTransfer);
  });
  window.addEventListener('drop', e => {
    const dt = e.dataTransfer;
    const files = dt && Array.prototype.indexOf.call(dt.types, 'Files') >= 0;
    if ((own || !files) && !e.defaultPrevented && !editable(e.target)) e.preventDefault();
    own = false;
  });
})();"#;

/// A drag with files entered the page (from the desktop): show the zone.
pub fn drag_external_entered_page() {
    if !crate::views::OUTSIDE_DRAGS {
        return;
    }
    eprintln!("[drop] page drag enter: external files (DOM dragenter)");
    crate::views::set_drop_visible(true);
}

thread_local! {
    /// The address of the link the page said it is dragging (empty: none, or not a link).
    static DRAG_LINK: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// A drag started inside the page: show the zone. `link`: the dragged link's address, if any.
pub fn drag_started_in_page(said: &str) {
    if !crate::views::OUTSIDE_DRAGS {
        return;
    }
    eprintln!("[drop] drag started in page");
    let (link, pic) = said.split_once('\t').unwrap_or((said, ""));
    let pic = if (pic.starts_with("https://") || pic.starts_with("http://")) && pic.len() <= 8192 {
        pic.to_string()
    } else {
        String::new()
    };
    crate::box_store::set_drag_picture(link.trim(), pic);
    let link = link.trim();
    let link =
        if (link.starts_with("https://") || link.starts_with("http://")) && link.len() <= 8192 {
            link.to_string()
        } else {
            String::new()
        };
    DRAG_LINK.with(|l| *l.borrow_mut() = link);
    crate::views::set_drop_visible(true);
}

/// The address to save for a dropped link: Chromium's `about:blank#blocked` stand-in (or any
/// address that is not a web one) gives way to the link the page said it was dragging.
fn real_link(data: &str) -> String {
    let web = data.starts_with("https://") || data.starts_with("http://");
    let page = DRAG_LINK.with(|l| l.borrow().clone());
    if !web && data.starts_with("about:") && !page.is_empty() {
        eprintln!("[drop] {data} replaced by the page's link");
        return page;
    }
    data.to_string()
}

/// The link to save for a dropped picture the page said sits inside a link (`page_link`), unless
/// that link only opens the picture itself (a gallery's full-size image).
fn picture_link(page_link: &str, src: &str) -> Option<String> {
    if page_link.is_empty() || page_link == src {
        return None;
    }
    let path = page_link
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    let image = [
        ".jpg", ".jpeg", ".png", ".gif", ".webp", ".avif", ".svg", ".bmp",
    ]
    .iter()
    .any(|e| path.ends_with(e));
    (!image).then(|| page_link.to_string())
}

/// The page's drag ended (dropped on the page or cancelled). Moving onto the zone is not an
/// end: the page sees `dragleave`, but the drag goes on.
pub fn drag_ended_in_page() {
    // The zone's own drop handler hides it after delivery; give a drop on it a moment. A drop
    // that was just caught hides the zone itself, once the catch has played.
    crate::bridge::post_ui_delayed(250, || {
        if !catching() {
            crate::views::set_drop_visible(false);
        }
    });
}

thread_local! {
    static CAUGHT_AT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

fn catching() -> bool {
    CAUGHT_AT.with(|c| {
        c.get()
            .is_some_and(|t| t.elapsed() < Duration::from_millis(CATCH_MS as u64 + 200))
    })
}

/// The paths of the files in the drag now over the window, as CEF's drag data gives them (the
/// web layer never supplies a path). Replaced by every new drag, taken by the drop.
static DRAG_FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

/// A drag entered the page or the zone: remember the files in it (none for a drag of page content).
pub fn remember_files(data: &DragData) {
    let mut files = Vec::new();
    if data.is_file() == 1 {
        let mut list = CefStringList::new();
        data.file_paths(Some(&mut list));
        files = list.into_iter().map(PathBuf::from).collect();
    }
    if let Ok(mut v) = DRAG_FILES.lock() {
        *v = files;
    }
}

fn take_files() -> Vec<PathBuf> {
    DRAG_FILES
        .lock()
        .map(|mut v| std::mem::take(&mut *v))
        .unwrap_or_default()
}

/// A drag entered the page view (a drag from page content or from the desktop).
pub fn drag_entered_page(data: Option<&DragData>) {
    if !crate::views::OUTSIDE_DRAGS {
        return;
    }
    if let Some(d) = data {
        remember_files(d);
        let link = CefString::from(&d.link_url()).to_string();
        let frag = CefString::from(&d.fragment_text()).to_string();
        let file = d.is_file() == 1;
        eprintln!(
            "[drop] page drag enter: link={link:?} text={:?} file={file}",
            frag.chars().take(40).collect::<String>()
        );
    }
    crate::bridge::post_ui(|| crate::views::set_drop_visible(true));
}

/// The zone received an item. `kind` is link, image, text or file; `title` is the link's text or
/// the picture's alt text; `names` are the dropped files' names as the zone's page saw them.
pub fn received(kind: &str, data: &str, title: &str, names: &str) {
    eprintln!(
        "[drop] RECEIVED kind={kind} data={}",
        data.chars().take(200).collect::<String>()
    );
    CAUGHT_AT.with(|c| c.set(Some(Instant::now())));
    // The zone stays for the catch, then goes.
    crate::bridge::post_ui_delayed(CATCH_MS, || crate::views::set_drop_visible(false));
    match kind {
        // A thumbnail inside a link (a video in YouTube's list, a post's picture): the thing
        // dragged is what the link opens, not the picture or the page it sits on.
        "image" => match DRAG_LINK.with(|l| picture_link(&l.borrow(), data)) {
            Some(link) => {
                eprintln!("[drop] picture inside a link: saving the link");
                crate::box_store::save_link(&link, title)
            }
            None => match crate::views::shown_tab() {
                Some(tab) => crate::box_store::save_image(tab, data, title),
                None => eprintln!("[drop] a picture was dropped with no page shown"),
            },
        },
        "link" => crate::box_store::save_link(&real_link(data), title),
        "text" => crate::box_store::save_quote(data),
        "file" => crate::box_store::save_files(take_files(), names),
        other => eprintln!("[drop] unknown kind {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::picture_link;

    #[test]
    fn a_picture_inside_a_link_saves_the_link() {
        let v = "https://www.youtube.com/watch?v=abc";
        assert_eq!(
            picture_link(v, "https://i.ytimg.com/vi/abc/hq.jpg").as_deref(),
            Some(v)
        );
        assert_eq!(picture_link("", "https://x/a.jpg"), None);
        assert_eq!(
            picture_link("https://x/full.JPG?w=2", "https://x/a.jpg"),
            None
        );
        assert_eq!(picture_link("https://x/a.jpg", "https://x/a.jpg"), None);
    }
}
