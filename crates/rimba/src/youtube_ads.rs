//! YouTube's ads. YouTube serves them from its own servers, inside the same answers as the video,
//! so blocking addresses (the filter lists) misses most of them. On a YouTube page, while the
//! blocker is on for it, Rimba runs `SCRIPT` when the page starts loading. It:
//!
//! - takes the ad entries out of the player's data (`adPlacements`, `playerAds`, `adSlots`, ...)
//!   wherever the page reads it: the first page's `ytInitialPlayerResponse`, `JSON.parse`, and
//!   the player's `fetch` answers. With no ads in it, the player plays none;
//! - skips an ad that comes through anyway: muted, played to its end, Skip clicked;
//! - hides the ad boxes in the page (feed, sidebar, banner, overlay).
//!
//! The script has to be in place before the page's own scripts run (they read the player data
//! as the page loads), so it is given to the page's browser with DevTools'
//! `Page.addScriptToEvaluateOnNewDocument` when a tab's browser is made (`attach`); it does
//! nothing outside YouTube. Turning the blocker off, or YouTube on its allow list, takes it back
//! (`refresh`). It is also run at load start
//! (views.rs), for YouTube embedded in other sites.
//!
//! It is Rimba's own (not a copy of another blocker's scriptlets). YouTube changes its pages;
//! when ads come back, the keys and selectors here are what to look at first.

use cef::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI32, Ordering};

/// DevTools message ids for these commands (apart from the screenshot ones in page_menu.rs).
static NEXT_ID: AtomicI32 = AtomicI32::new(700_000);

#[derive(Default)]
struct Added {
    /// Keeps the observer that hears the command's answer.
    _observer: Option<Registration>,
    /// The id of the add command, until its answer comes.
    pending: i32,
    /// The script's identifier, for `Page.removeScriptToEvaluateOnNewDocument`.
    script: Option<String>,
    /// Taken back before the answer came: removed as soon as it does.
    unwanted: bool,
}

thread_local! {
    /// By browser id: the script given to that page's browser.
    static ADDED: RefCell<HashMap<i32, Added>> = RefCell::new(HashMap::new());
}

/// The blocker is on for YouTube (its address as the allow list sees it).
fn wanted() -> bool {
    script_for("https://www.youtube.com/").is_some()
}

/// A tab's browser was made: give it the script when the blocker is on for YouTube.
pub fn attach(browser: &Browser) {
    if wanted() {
        add(browser);
    }
}

/// The blocker was turned on or off, or the allow list changed: every tab's browser gets the
/// script, or loses it. Pages already open keep what they have until they load again.
pub fn refresh() {
    let want = wanted();
    for b in crate::tabs::all_browsers() {
        if want {
            add(&b);
        } else {
            take_back(&b);
        }
    }
}

fn add(browser: &Browser) {
    let Some(host) = browser.host() else { return };
    let bid = browser.identifier();
    ADDED.with(|a| {
        let mut a = a.borrow_mut();
        let e = a.entry(bid).or_default();
        e.unwanted = false;
        if e.pending != 0 || e.script.is_some() {
            return;
        }
        if e._observer.is_none() {
            let mut obs = AddObserver::new(bid);
            e._observer = host.add_dev_tools_message_observer(Some(&mut obs));
        }
        // Scripts for new documents run only while the Page domain is on.
        let enable = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        host.execute_dev_tools_method(enable, Some(&CefString::from("Page.enable")), None);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let mut params = dictionary_value_create();
        if let Some(p) = params.as_mut() {
            p.set_string(
                Some(&CefString::from("source")),
                Some(&CefString::from(SCRIPT)),
            );
        }
        let method = CefString::from("Page.addScriptToEvaluateOnNewDocument");
        let sent = host.execute_dev_tools_method(id, Some(&method), params.as_mut());
        if sent == id {
            e.pending = id;
        }
        if std::env::var_os("RIMBA_DEBUG").is_some() {
            eprintln!("[adblock] youtube script for browser {bid}: command {id} answered {sent}");
        }
    });
}

fn take_back(browser: &Browser) {
    let Some(host) = browser.host() else { return };
    ADDED.with(|a| {
        let mut a = a.borrow_mut();
        let Some(e) = a.get_mut(&browser.identifier()) else {
            return;
        };
        if let Some(script) = e.script.take() {
            remove(&host, &script);
        } else if e.pending != 0 {
            e.unwanted = true;
        }
    });
}

fn remove(host: &BrowserHost, script: &str) {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let mut params = dictionary_value_create();
    if let Some(p) = params.as_mut() {
        p.set_string(
            Some(&CefString::from("identifier")),
            Some(&CefString::from(script)),
        );
    }
    let method = CefString::from("Page.removeScriptToEvaluateOnNewDocument");
    host.execute_dev_tools_method(id, Some(&method), params.as_mut());
}

/// The browser `bid` is closed.
pub fn forget(bid: i32) {
    ADDED.with(|a| a.borrow_mut().remove(&bid));
}

wrap_dev_tools_message_observer! {
    struct AddObserver {
        bid: i32,
    }

    impl DevToolsMessageObserver {
        fn on_dev_tools_method_result(
            &self,
            browser: Option<&mut Browser>,
            message_id: i32,
            success: i32,
            result: Option<&[u8]>,
        ) {
            let script = (success == 1)
                .then(|| result.and_then(|r| serde_json::from_slice::<serde_json::Value>(r).ok()))
                .flatten()
                .and_then(|v| v.get("identifier").and_then(|d| d.as_str()).map(str::to_string));
            let host = browser.and_then(|b| b.host());
            let bid = self.bid;
            crate::bridge::post_ui(move || {
                ADDED.with(|a| {
                    let mut a = a.borrow_mut();
                    let Some(e) = a.get_mut(&bid) else { return };
                    if e.pending != message_id {
                        return;
                    }
                    e.pending = 0;
                    if std::env::var_os("RIMBA_DEBUG").is_some() {
                        eprintln!("[adblock] youtube script added to browser {bid}: {script:?}");
                    }
                    match (script, e.unwanted) {
                        (Some(s), true) => {
                            e.unwanted = false;
                            if let Some(h) = host {
                                remove(&h, &s);
                            }
                        }
                        (s, _) => e.script = s,
                    }
                });
            });
        }
    }
}

/// True for a YouTube page, where `SCRIPT` runs.
pub fn applies(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let host = host.split(':').next().unwrap_or("");
    ["youtube.com", "youtube-nocookie.com"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

/// The script for a page at `url`, or None when it is not YouTube or the blocker is off for it.
pub fn script_for(url: &str) -> Option<&'static str> {
    (applies(url) && !crate::settingsview::adblock_skips(url)).then_some(SCRIPT)
}

pub const SCRIPT: &str = r#"(()=>{
  if (!/(^|\.)youtube(-nocookie)?\.com$/.test(location.hostname)) return;
  if (window.__rimbaYt) return; window.__rimbaYt = 1;
  const KEYS = ['adPlacements', 'playerAds', 'adSlots', 'adBreakHeartbeatParams', 'adBreakParams'];
  const clean = (o) => {
    try {
      if (!o || typeof o !== 'object') return o;
      for (const k of KEYS) if (k in o) delete o[k];
      if (o.playerResponse && typeof o.playerResponse === 'object') clean(o.playerResponse);
      if (Array.isArray(o)) for (const x of o) if (x && x.playerResponse) clean(x.playerResponse);
    } catch (_) {}
    return o;
  };
  const hasAds = (o) => o && typeof o === 'object' && (KEYS.some((k) => k in o) || (o.playerResponse && typeof o.playerResponse === 'object'));
  // The first page sets it from an inline script (`var ytInitialPlayerResponse = {...}`).
  try {
    let v = clean(window.ytInitialPlayerResponse);
    Object.defineProperty(window, 'ytInitialPlayerResponse', { configurable: true, get: () => v, set: (x) => { v = clean(x); } });
  } catch (_) {}
  const parse = JSON.parse;
  JSON.parse = function (...a) { const r = parse.apply(this, a); return hasAds(r) ? clean(r) : r; };
  const json = Response.prototype.json;
  Response.prototype.json = function () { return json.call(this).then((r) => (hasAds(r) ? clean(r) : r)); };

  // Ad boxes in the page.
  const CSS = `#masthead-ad, #player-ads, #panels > ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"],
    ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-banner-promo-renderer, ytd-statement-banner-renderer,
    ytd-promoted-sparkles-web-renderer, ytd-promoted-video-renderer, ytd-compact-promoted-video-renderer,
    ytd-display-ad-renderer, ytd-action-companion-ad-renderer, ytd-player-legacy-desktop-watch-ads-renderer,
    ytd-merch-shelf-renderer, ytd-rich-item-renderer:has(ytd-ad-slot-renderer), ytd-rich-section-renderer:has(ytd-statement-banner-renderer),
    .ytp-ad-overlay-container, .ytp-ad-image-overlay, .ytp-featured-product, ytm-promoted-sparkles-web-renderer, ad-slot-renderer
    { display: none !important; }`;
  const style = () => {
    const root = document.head || document.documentElement;
    if (!root) return false;
    if (!document.getElementById('rimba-yt-ads')) { const s = document.createElement('style'); s.id = 'rimba-yt-ads'; s.textContent = CSS; root.appendChild(s); }
    return true;
  };
  if (!style()) document.addEventListener('readystatechange', style, { once: true });
  document.addEventListener('DOMContentLoaded', style, { once: true });

  // An ad that comes through: muted, played to its end, skipped. The video's own sound and speed
  // come back when it is over.
  let skipping = null;
  setInterval(() => {
    style();
    const p = document.querySelector('.html5-video-player.ad-showing, .html5-video-player.ad-interrupting');
    const v = (p || document).querySelector('video.html5-main-video, video');
    if (p && v) {
      if (!skipping) skipping = { muted: v.muted, rate: v.playbackRate };
      v.muted = true;
      if (isFinite(v.duration) && v.duration > 0 && v.currentTime < v.duration - 0.1) v.currentTime = v.duration - 0.05;
      for (const b of document.querySelectorAll('.ytp-skip-ad-button, .ytp-ad-skip-button, .ytp-ad-skip-button-modern, .ytp-ad-skip-button-container button')) b.click();
    } else if (skipping && v) {
      v.muted = skipping.muted;
      v.playbackRate = skipping.rate;
      skipping = null;
    }
  }, 250);
})();"#;

#[cfg(test)]
mod tests {
    use super::applies;

    #[test]
    fn youtube_pages_only() {
        assert!(applies("https://www.youtube.com/watch?v=x"));
        assert!(applies("https://youtube.com/"));
        assert!(applies("https://m.youtube.com/watch?v=x"));
        assert!(applies("https://www.youtube-nocookie.com/embed/x"));
        assert!(!applies("https://notyoutube.com/"));
        assert!(!applies("https://example.com/?u=youtube.com"));
        assert!(!applies("https://youtube.com.evil.example/"));
        assert!(!applies("rimba://settings"));
    }
}
