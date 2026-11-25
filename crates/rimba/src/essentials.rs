//! Daily essentials that act on the active page: find in page and zoom.
//! (Downloads are in `downloads.rs`; fullscreen video is `views::set_fullscreen`.)

use cef::*;
use std::cell::RefCell;

use crate::messages::{self, FindResult, Toast};
use crate::views;

thread_local! {
    static LAST_FIND: RefCell<String> = const { RefCell::new(String::new()) };
}

wrap_find_handler! {
    pub struct PageFindHandler {
        tab: u32,
    }

    impl FindHandler {
        fn on_find_result(
            &self,
            _browser: Option<&mut Browser>,
            _identifier: i32,
            count: i32,
            _selection_rect: Option<&Rect>,
            active_match_ordinal: i32,
            _final_update: i32,
        ) {
            if crate::tabs::active_id() == Some(self.tab) {
                views::emit_sidebar(
                    "find.result",
                    &messages::to_json(&FindResult { count, active: active_match_ordinal }),
                );
            }
        }
    }
}

/// A new search (or an edit of the text): highlight from the top.
pub fn find_start(text: &str) {
    LAST_FIND.with(|l| *l.borrow_mut() = text.to_string());
    views::with_page_browser(|b| {
        if let Some(h) = b.host() {
            if text.is_empty() {
                h.stop_finding(1);
            } else {
                h.find(Some(&CefString::from(text)), 1, 0, 0);
            }
        }
    });
}

pub fn find_step(forward: bool) {
    let text = LAST_FIND.with(|l| l.borrow().clone());
    if text.is_empty() {
        return;
    }
    views::with_page_browser(|b| {
        if let Some(h) = b.host() {
            h.find(Some(&CefString::from(text.as_str())), forward as i32, 0, 1);
        }
    });
}

pub fn find_stop() {
    LAST_FIND.with(|l| l.borrow_mut().clear());
    views::with_page_browser(|b| {
        if let Some(h) = b.host() {
            h.stop_finding(1);
        }
    });
}

/// Chrome's zoom steps, as factors.
const STEPS: [f64; 17] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

/// Chromium's zoom level is the log, base 1.2, of the factor.
fn level_of(factor: f64) -> f64 {
    factor.ln() / 1.2f64.ln()
}

fn next_step(level: f64, dir: i32) -> f64 {
    let factor = 1.2f64.powf(level);
    let pick = if dir > 0 {
        STEPS.iter().copied().find(|s| *s > factor * 1.01)
    } else {
        STEPS.iter().rev().copied().find(|s| *s < factor / 1.01)
    };
    pick.unwrap_or(if dir > 0 { 5.0 } else { 0.25 })
}

/// Zoom the active page's site: `dir` 1 in, -1 out, 0 back to 100 %. Per site: Chromium keeps
/// the level by host, so other tabs on the same site follow, and it is remembered.
pub fn zoom(dir: i32) {
    let mut percent = None;
    views::with_page_browser(|b| {
        let Some(h) = b.host() else { return };
        let level = if dir == 0 {
            0.0
        } else {
            level_of(next_step(h.zoom_level(), dir))
        };
        h.set_zoom_level(level);
        percent = Some((1.2f64.powf(level) * 100.0).round() as i32);
    });
    if let Some(p) = percent {
        views::emit_sidebar(
            "toast",
            &messages::to_json(&Toast {
                text: format!("Zoom {p}%"),
                kind: Some("zoom".into()),
                action_id: None,
            }),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_walk_chromes_list() {
        assert!((1.2f64.powf(level_of(1.5)) - 1.5).abs() < 1e-9);
        assert_eq!(next_step(0.0, 1), 1.1);
        assert_eq!(next_step(0.0, -1), 0.9);
        assert_eq!(next_step(level_of(5.0), 1), 5.0);
        assert_eq!(next_step(level_of(0.25), -1), 0.25);
    }
}
