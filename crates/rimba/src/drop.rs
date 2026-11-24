//! Right-edge drop zone logic: show the zone when a drag reaches the page, log what the
//! zone receives. Items are logged, not stored (storage is the Box, phase 5).

use cef::*;

/// A drag entered the page view (a drag from page content or from the desktop).
pub fn drag_entered_page(data: Option<&DragData>) {
    if let Some(d) = data {
        let link = CefString::from(&d.link_url()).to_string();
        let frag = CefString::from(&d.fragment_text()).to_string();
        let file = d.is_file() == 1;
        eprintln!("[drop] page drag enter: link={link:?} text={:?} file={file}", frag.chars().take(40).collect::<String>());
    }
    crate::bridge::post_ui(|| crate::views::set_drop_visible(true));
}

/// The zone received an item. `kind` is link, image, text or file.
pub fn received(kind: &str, data: &str) {
    eprintln!("[drop] RECEIVED kind={kind} data={data}");
    crate::views::emit_sidebar("toast", &format!("{{\"text\":\"Saved to Unsorted\",\"kind\":{}}}", crate::views::json_str(kind)));
    crate::views::set_drop_visible(false);
}
