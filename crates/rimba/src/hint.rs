//! The Save hint: hover a picture or a link and a quiet "Save" tab shows at the right edge of
//! the page, fixed at its vertical centre. A click on it saves what was hovered (or the page, when
//! nothing is).
//!
//! The page's injected script (`HINT_SCRIPT`) only reports what is under the pointer, through
//! `console.debug`, the channel `drop.rs` uses. A page can send that message itself, so a report
//! is treated as what it is, a claim: it can make the hint show and offer to save what the page
//! says, and nothing is saved until a real click on Rimba's own hint window. A picture is
//! accepted only at an http(s) or data:image address, a link only at http(s), at the length
//! `box_store` allows. The hint is a window of its own that never takes the keyboard, and it is
//! not shown while a drag is on, with the command bar open, in fullscreen, or for a tab that is
//! not the shown one.

use std::cell::{Cell, RefCell};

use crate::messages::{self, HintShow};
use crate::{box_store, tabs, views};

pub const MSG_HOVER: &str = "__rimba:hover__";
pub const MSG_HOVER_END: &str = "__rimba:hoverend__";

/// How long the hint stays after the pointer left what it was on (time to reach the hint).
const LINGER_MS: i64 = 500;
/// ...and after the pointer left the hint itself.
const LEAVE_MS: i64 = 300;

/// Injected into every page's main frame when it starts loading. Reports the picture (64 px or
/// more each way) or link under the pointer when it changes, now and then while the pointer moves
/// on it, and when the pointer leaves it.
pub const HINT_SCRIPT: &str = r#"(()=>{
  if (window.__rimbaHint || window.top !== window) return; window.__rimbaHint = 1;
  const d = document; let cur = null, last = 0, tm = 0;
  const find = (t) => {
    if (!t || !t.closest) return null;
    const img = t.closest('img');
    if (img) {
      const r = img.getBoundingClientRect(), u = img.currentSrc || img.src;
      if (u && u.length <= 8192 && r.width >= 64 && r.height >= 64) return { el: img, k: 'image', u, t: img.alt || img.title || '' };
    }
    const a = t.closest('a[href]');
    if (a && a.href && a.href.length <= 8192) return { el: a, k: 'link', u: a.href, t: (a.innerText || a.textContent || '').trim().replace(/\s+/g, ' ').slice(0, 200) || a.title || '' };
    return null;
  };
  const say = (o) => console.debug('__rimba:hover__' + JSON.stringify({ k: o.k, u: o.u, t: o.t }));
  const end = () => { clearTimeout(tm); if (cur) { cur = null; console.debug('__rimba:hoverend__'); } };
  d.addEventListener('mouseover', (e) => {
    const o = find(e.target);
    if (!o) return end();
    if (cur && cur.el === o.el) return;
    cur = o; last = Date.now();
    say(o);
  }, true);
  // Still on it: say so now and then, so the hint stays while the pointer is on it.
  d.addEventListener('mousemove', () => {
    if (!cur) return;
    clearTimeout(tm);
    const n = Date.now();
    if (n - last > 150) { last = n; say(cur); }
    else tm = setTimeout(() => { if (cur) { last = Date.now(); say(cur); } }, 160);
  }, true);
  d.documentElement.addEventListener('mouseleave', end);
  d.addEventListener('dragstart', end, true);
})();"#;

#[derive(Clone)]
struct Target {
    tab: u32,
    image: bool,
    url: String,
    title: String,
}

thread_local! {
    static TARGET: RefCell<Option<Target>> = const { RefCell::new(None) };
    /// Bumped by every show, leave and hide, so an old timer never hides a newer hint.
    static GENERATION: Cell<u32> = const { Cell::new(0) };
    /// The pointer is on the hint window: it stays.
    static HELD: Cell<bool> = const { Cell::new(false) };
}

fn bump() -> u32 {
    GENERATION.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    })
}

/// What the claim has to look like to be offered: the kind and the address.
fn acceptable(image: bool, url: &str) -> bool {
    if image {
        let lower = url.to_ascii_lowercase();
        (url.len() <= box_store::MAX_URL && tabs::linkable(url)) || lower.starts_with("data:image/")
    } else {
        url.len() <= box_store::MAX_URL && tabs::linkable(url)
    }
}

/// The page of `tab` reported a hover (`json` is the part after the message prefix).
pub fn reported(tab: u32, json: &str) {
    // The hint no longer shows on a hover: hovering a picture or a link near the edge made it
    // appear at random. While something is dragged the drop zone (`drop.rs`) is the Save target
    // (it shows for a page drag, files from outside, a held tab), and saving without a drag stays
    // on Ctrl+D and the command bar. `RIMBA_HOVER_HINT=1` brings the old hover back.
    if !std::env::var("RIMBA_HOVER_HINT").is_ok_and(|v| v == "1") {
        return;
    }
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return;
    };
    let kind = v.get("k").and_then(|x| x.as_str()).unwrap_or("");
    let url = v.get("u").and_then(|x| x.as_str()).unwrap_or("");
    let title = v.get("t").and_then(|x| x.as_str()).unwrap_or("");
    let image = match kind {
        "image" => true,
        "link" => false,
        _ => return,
    };
    if views::shown_tab() != Some(tab) || !acceptable(image, url) {
        return;
    }
    let blocked = views::with_ui(|ui| ui.drop_visible || ui.cmd_open || ui.fullscreen);
    if blocked {
        return;
    }
    // The same thing again (the pointer moved on it): the hint stays where it is.
    let same = TARGET.with(|t| {
        t.borrow()
            .as_ref()
            .is_some_and(|x| x.tab == tab && x.image == image && x.url == url)
    }) && views::with_ui(|ui| ui.hint_open);
    TARGET.with(|t| {
        *t.borrow_mut() = Some(Target {
            tab,
            image,
            url: url.to_string(),
            title: title.chars().take(300).collect(),
        })
    });
    bump();
    HELD.with(|h| h.set(false));
    if views::show_hint_window() && !same {
        views::emit_hint(
            "hint.show",
            &messages::to_json(&HintShow {
                kind: if image { "image" } else { "link" }.into(),
            }),
        );
    }
}

/// The pointer left what was hovered on `tab`'s page: the hint goes after a moment, unless the
/// pointer is on it by then.
pub fn ended(tab: u32) {
    if views::shown_tab() != Some(tab) {
        return;
    }
    schedule_hide(LINGER_MS);
}

fn schedule_hide(ms: i64) {
    let mine = bump();
    crate::bridge::post_ui_delayed(ms, move || {
        if GENERATION.with(|g| g.get()) == mine && !HELD.with(|h| h.get()) {
            hide();
        }
    });
}

/// The pointer is on the hint window.
pub fn hold() {
    bump();
    HELD.with(|h| h.set(true));
}

/// The pointer left the hint window.
pub fn leave() {
    HELD.with(|h| h.set(false));
    schedule_hide(LEAVE_MS);
}

/// Hide the hint now and forget what it offered.
pub fn hide() {
    bump();
    HELD.with(|h| h.set(false));
    TARGET.with(|t| *t.borrow_mut() = None);
    views::hide_hint_window();
}

/// A click on the hint: save what it offered, or the page when it offers nothing.
pub fn save() {
    let target = TARGET.with(|t| t.borrow_mut().take());
    hide();
    // The click gave the hint window the pointer, perhaps the keyboard: back to the page.
    tabs::refocus();
    match target {
        Some(t) if t.image => box_store::save_image(t.tab, &t.url, &t.title),
        Some(t) => box_store::save_link(&t.url, &t.title),
        None => box_store::save_page(),
    }
}

#[cfg(test)]
mod tests {
    use super::acceptable;

    #[test]
    fn only_web_addresses_are_offered() {
        assert!(acceptable(true, "https://a.test/x.png"));
        assert!(acceptable(true, "http://a.test/x.png"));
        assert!(acceptable(true, "data:image/png;base64,AAAA"));
        assert!(acceptable(false, "https://a.test/page"));
        for bad in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "chrome://settings",
            "rimba://ui/index.html",
            "blob:https://a.test/x",
            "ftp://a.test/x",
            "",
        ] {
            assert!(!acceptable(true, bad), "{bad}");
            assert!(!acceptable(false, bad), "{bad}");
        }
        // A data: address is a picture, never a link.
        assert!(!acceptable(false, "data:text/html,<b>x</b>"));
        assert!(!acceptable(true, "data:text/html,<b>x</b>"));
        assert!(!acceptable(
            false,
            &format!("https://a.test/{}", "x".repeat(9000))
        ));
    }
}
