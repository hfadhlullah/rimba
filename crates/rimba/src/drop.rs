//! Right-edge drop zone logic: show the zone when a drag reaches the page, log what the
//! zone receives. Items are logged, not stored (storage is the Box, phase 5).

use cef::*;

pub const MSG_DRAG_START: &str = "__rimba:dragstart__";
pub const MSG_DRAG_EXTERNAL: &str = "__rimba:dragexternal__";
pub const MSG_DRAG_END: &str = "__rimba:dragend__";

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
  d.addEventListener('dragstart', () => console.debug('__rimba:dragstart__'), true);
  d.addEventListener('dragenter', e => { const t = e.dataTransfer && e.dataTransfer.types; if (t && Array.prototype.indexOf.call(t, 'Files') >= 0) console.debug('__rimba:dragexternal__'); }, true);
  d.addEventListener('dragend', () => console.debug('__rimba:dragend__'), true);
  d.addEventListener('drop', () => console.debug('__rimba:dragend__'), true);
})();"#;

/// A drag with files entered the page (from the desktop): show the zone.
pub fn drag_external_entered_page() {
    eprintln!("[drop] page drag enter: external files (DOM dragenter)");
    crate::views::set_drop_visible(true);
}

/// A drag started inside the page: show the zone.
pub fn drag_started_in_page() {
    eprintln!("[drop] drag started in page");
    crate::views::set_drop_visible(true);
}

/// The page's drag ended (dropped on the page or cancelled). Moving onto the zone is not an
/// end: the page sees `dragleave`, but the drag goes on.
pub fn drag_ended_in_page() {
    // The zone's own drop handler hides it after delivery; give a drop on it a moment.
    crate::bridge::post_ui_delayed(250, || crate::views::set_drop_visible(false));
}

/// A drag entered the page view (a drag from page content or from the desktop).
pub fn drag_entered_page(data: Option<&DragData>) {
    if let Some(d) = data {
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

/// The zone received an item. `kind` is link, image, text or file.
pub fn received(kind: &str, data: &str) {
    eprintln!("[drop] RECEIVED kind={kind} data={data}");
    crate::views::emit_sidebar(
        "toast",
        &crate::messages::to_json(&crate::messages::Toast {
            text: "Saved to Unsorted".into(),
            kind: Some(kind.into()),
            action_id: None,
        }),
    );
    crate::views::set_drop_visible(false);
}
