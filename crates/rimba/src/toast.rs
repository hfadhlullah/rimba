//! The toast: a small overlay window at the bottom centre of the tab window with one line of
//! text and, when something can be undone, an Undo button. Created hidden at start with the
//! other overlays and shown, not built, each time. A new toast replaces the one shown.
//!
//! What Undo does is a closure the caller hands in; it is dropped (the change stays) when the
//! toast times out, is replaced, or is dismissed.

use std::cell::{Cell, RefCell};

use crate::messages::{self, Empty, ToastShow};
use crate::views;

/// How long a toast with Undo stays, and one without (DESIGN.md: 6 s for the Undo toast).
const UNDO_MS: i64 = 6000;
const PLAIN_MS: i64 = 3000;

thread_local! {
    static UNDO: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    /// Bumped by every show and hide, so an old timer does not hide a newer toast.
    static GENERATION: Cell<u32> = const { Cell::new(0) };
}

/// Show `text`. With `undo`, the toast has an Undo button that runs it.
pub fn show(text: &str, undo: Option<Box<dyn FnOnce()>>) {
    show_with(text, undo, None, false);
}

/// Show `text` at the page's bottom right with a `label` button that runs `action` (a finished
/// download: "Show"), for the 6 s an Undo toast stays.
pub fn show_action(text: &str, label: &str, action: Box<dyn FnOnce()>) {
    show_with(text, Some(action), Some(label.to_string()), true);
}

fn show_with(text: &str, undo: Option<Box<dyn FnOnce()>>, label: Option<String>, right: bool) {
    views::with_ui(|ui| ui.toast_right = right);
    let has_undo = undo.is_some();
    UNDO.with(|u| *u.borrow_mut() = undo);
    let mine = GENERATION.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    });
    // The page first: it renders while the window is being mapped.
    views::emit_toast(
        "toast.show",
        &messages::to_json(&ToastShow {
            text: text.to_string(),
            undo: has_undo,
            label,
        }),
    );
    if !views::show_toast_window() {
        UNDO.with(|u| *u.borrow_mut() = None);
        return;
    }
    let ms = if has_undo { UNDO_MS } else { PLAIN_MS };
    crate::bridge::post_ui_delayed(ms, move || {
        if GENERATION.with(|g| g.get()) == mine {
            hide();
        }
    });
}

/// The toast's Undo button.
pub fn undo() {
    let action = UNDO.with(|u| u.borrow_mut().take());
    hide();
    if let Some(run) = action {
        run();
    }
    // Clicking Undo gave the toast the keyboard: with the Box open it goes back to the Box.
    if crate::boxview::is_open() {
        crate::tabs::refocus();
    }
}

/// Hide the toast; what it could undo stays done.
pub fn hide() {
    GENERATION.with(|g| g.set(g.get().wrapping_add(1)));
    UNDO.with(|u| *u.borrow_mut() = None);
    if views::with_ui(|ui| ui.toast_open) {
        views::hide_toast_window();
        views::emit_toast("toast.hide", &messages::to_json(&Empty {}));
    }
}
