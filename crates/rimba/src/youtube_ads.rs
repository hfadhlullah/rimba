//! YouTube's ads. YouTube serves them from its own servers, inside the same answers as the video,
//! so blocking addresses (the filter lists) misses most of them. On a YouTube page, while the
//! blocker is on for it, Rimba runs `SCRIPT` when the page starts loading. It:
//!
//! - asks for the video with a player setting for which YouTube answers without ads (`ask`);
//! - takes the ad entries out of the player's data (`adPlacements`, `adSlots`) wherever the page
//!   reads it: the first page's `ytInitialPlayerResponse`, `JSON.parse`, and the player's `fetch`
//!   answers. With no ads in it, the player plays none;
//! - keeps YouTube's ad blocker check quiet: its `onAbnormalityDetected` callback, its ad script's
//!   mark (`google_ad_status`), the wait it adds, and the clean `fetch` it takes from an iframe;
//! - when the "Ad blockers violate YouTube's Terms of Service" wall comes anyway (the first page's
//!   answer is made before the script can ask differently), loads the video again, asking in
//!   another way each time (`MODES`). When none works the wall stays, so the reason is seen;
//! - skips an ad that comes through anyway: muted, played to its end, Skip clicked;
//! - hides the ad boxes in the page (feed, sidebar, banner, overlay). Not `#player-ads`, the
//!   product and merchandise boxes: YouTube looks whether those are hidden.
//!
//! The script has to be in place before the page's own scripts run (they read the player data
//! as the page loads), so it is given to the page's browser with DevTools'
//! `Page.addScriptToEvaluateOnNewDocument` when a tab's browser is made (`attach`); it does
//! nothing outside YouTube. Turning the blocker off, or YouTube on its allow list, takes it back
//! (`refresh`). It is also run at load start
//! (views.rs), for YouTube embedded in other sites.
//!
//! It is Rimba's own (not a copy of another blocker's scriptlets; uBlock Origin's and AdGuard's
//! YouTube rules show which ways work at the moment). YouTube changes its pages;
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
  // Proxies, so the page's own look at these functions shows native code.
  const wrap = (o, k, apply) => { try { o[k] = new Proxy(o[k], { apply }); } catch (_) {} };

  // The player's data without its ads. `playerAds` stays: it plays nothing.
  const KEYS = ['adPlacements', 'adSlots'];
  const strip = (o) => {
    if (!o || typeof o !== 'object') return;
    for (const k of KEYS) if (k in o) delete o[k];
    // An answer asked for with `ask`'s setting starts muted, with a "tap to unmute" message.
    const audio = o.playerConfig?.audioConfig;
    if (audio?.muteOnStart && location.pathname === '/watch') {
      delete audio.muteOnStart;
      if (Array.isArray(o.messages)) o.messages = o.messages.filter((m) => !m?.youThereRenderer);
    }
  };
  const clean = (r) => {
    try {
      // `get_watch` answers with a list; its parts hold the player's data.
      for (const o of Array.isArray(r) ? r.slice(0, 20) : [r]) if (o && typeof o === 'object') { strip(o); strip(o.playerResponse); }
    } catch (_) {}
    return r;
  };
  // The first page sets it from an inline script (`var ytInitialPlayerResponse = {...}`).
  try {
    let v = clean(window.ytInitialPlayerResponse);
    Object.defineProperty(window, 'ytInitialPlayerResponse', { configurable: true, get: () => v, set: (x) => { v = clean(x); } });
  } catch (_) {}
  wrap(JSON, 'parse', (f, t, a) => clean(Reflect.apply(f, t, a)));
  wrap(Response.prototype, 'json', (f, t, a) => Reflect.apply(f, t, a).then(clean));

  // How the page asks for a video: a player setting (`params`) for which YouTube answers with the
  // video and no ads. The next one is used when an answer is walled. (Asking as a channel page,
  // `clientScreen: 'CHANNEL'`, brings no ads either, but every video is refused: December 2026.)
  const MODES = ['eAFgAQ', 'oAEBogYBLg'];
  let mode = 0;
  const ask = (o) => {
    if (o?.context?.client?.clientName !== 'WEB' || /^\/(shorts|tv|embed)(\/|$)/.test(location.pathname)) return o;
    // A copy: the page keeps using its own object. A setting of the page's own stays.
    const set = (q) => (q.playbackContext && !q.params ? { ...q, params: MODES[mode] } : q);
    return o.playerRequest ? { ...o, playerRequest: set(o.playerRequest) } : set(o);
  };
  wrap(JSON, 'stringify', (f, t, a) => {
    try { if (a[0] && typeof a[0] === 'object') a = [ask(a[0]), ...a.slice(1)]; } catch (_) {}
    return Reflect.apply(f, t, a);
  });

  // The ad blocker check.
  try { Object.defineProperty(window, 'google_ad_status', { configurable: true, get: () => 1, set: () => {} }); } catch (_) {}
  const source = Function.prototype.toString;
  const has = (f, text) => { try { return typeof f === 'function' && source.call(f).includes(text); } catch (_) { return false; } };
  wrap(Promise.prototype, 'then', (f, t, a) => Reflect.apply(f, t, has(a[0], 'onAbnormalityDetected') ? [() => {}, ...a.slice(1)] : a));
  wrap(window, 'setTimeout', (f, t, a) => Reflect.apply(f, t, a[1] === 17000 && has(a[0], '[native code]') ? [a[0], 17, ...a.slice(2)] : a));
  wrap(Node.prototype, 'appendChild', (f, t, a) => {
    const r = Reflect.apply(f, t, a);
    try {
      if (r instanceof HTMLIFrameElement && (!r.src || r.src === 'about:blank') && r.contentWindow) {
        const w = r.contentWindow; w.fetch = window.fetch; w.Request = window.Request; w.JSON.parse = JSON.parse; w.JSON.stringify = JSON.stringify;
      }
    } catch (_) {}
    return r;
  });

  // The wall: load the video again, asking differently, at most once per mode for each video.
  let wallFor = '', tries = 0, wait = 0;
  const unwall = () => {
    const p = document.getElementById('movie_player'), r = p?.getPlayerResponse?.();
    if (!r?.playabilityStatus) return;
    const id = r.videoDetails?.videoId || new URLSearchParams(location.search).get('v');
    if (id !== wallFor) { wallFor = id; tries = 0; wait = 0; }
    if (r.playabilityStatus.errorScreen?.enforcementMessageViewModel) {
      if (!id || typeof p.loadVideoById !== 'function' || tries >= MODES.length || Date.now() < wait) return;
      if (tries) mode = (mode + 1) % MODES.length;
      tries++; wait = Date.now() + 4000;
      const at = parseInt(new URLSearchParams(location.search).get('t'), 10) || 0;
      p.loadVideoById(id, at);
    } else if (tries && r.playabilityStatus.status === 'OK') {
      // Playable now: the page still shows the first answer's screen.
      const s = document.querySelector('yt-playability-error-supported-renderers#error-screen');
      if (s && s.style.display !== 'none') s.style.setProperty('display', 'none', 'important');
      document.querySelector('ytd-watch-flexy[player-unavailable]')?.removeAttribute('player-unavailable');
    }
  };

  // Ad boxes in the page.
  const CSS = `#masthead-ad, #panels > ytd-engagement-panel-section-list-renderer[target-id="engagement-panel-ads"],
    ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, ytd-banner-promo-renderer, ytd-statement-banner-renderer,
    ytd-promoted-sparkles-web-renderer, ytd-promoted-video-renderer, ytd-compact-promoted-video-renderer,
    ytd-display-ad-renderer, ytd-action-companion-ad-renderer, ytd-player-legacy-desktop-watch-ads-renderer,
    ytd-rich-item-renderer:has(ytd-ad-slot-renderer), ytd-rich-section-renderer:has(ytd-statement-banner-renderer),
    .ytp-ad-overlay-container, .ytp-ad-image-overlay, ytm-promoted-sparkles-web-renderer, ad-slot-renderer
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
    try { unwall(); } catch (_) {}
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
