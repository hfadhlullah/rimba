//! `rimba://ui/...`: serves the built Svelte interface from the `ui/` folder next to the
//! executable, and receives bridge calls from the interface at `rimba://ui/_bridge/<cmd>`.

use cef::wrapper::stream_resource_handler::StreamResourceHandler;
use cef::*;
use std::path::PathBuf;
use std::sync::Mutex;

pub const SCHEME: &str = "rimba";
pub const HOST: &str = "ui";

fn ui_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("ui")))
        .unwrap_or_else(|| PathBuf::from("ui"))
}

fn mime_for(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("") {
        "html" => "text/html",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

/// Split `rimba://ui/<path>?<query>` into path and query.
fn path_and_query(url: &str) -> (String, String) {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let rest = rest.split_once('/').map(|(_, r)| r).unwrap_or("");
    let rest = rest.split('#').next().unwrap_or("");
    match rest.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (rest.to_string(), String::new()),
    }
}

fn respond(status: i32, mime: &str, body: Vec<u8>) -> Option<ResourceHandler> {
    let mut data = body;
    let stream = stream_reader_create_for_data(data.as_mut_ptr(), data.len())?;
    // The stream copies the data, so `data` may drop after this call.
    let handler = crate::scheme::status_handler(status, mime, stream);
    Some(handler)
}

fn status_handler(status: i32, mime: &str, stream: StreamReader) -> ResourceHandler {
    let text = match status {
        200 => "OK",
        403 => "Forbidden",
        _ => "Not Found",
    };
    let mut headers = CefStringMultimap::new();
    let _ = headers.append("Cache-Control", "no-store");
    StreamResourceHandler::new(
        status,
        text.to_string(),
        mime.to_string(),
        Some(headers),
        Some(stream),
    )
}

/// Browser ids of Rimba's own views (sidebar, drop zone, command bar, toast, hint, Box, Settings). Only these may use `rimba://`:
/// a web page can request any `rimba://` URL with an `<img>` or a `no-cors` fetch, so the
/// check is on the calling browser, never on the URL.
static TRUSTED_BROWSERS: Mutex<Vec<i32>> = Mutex::new(Vec::new());

pub fn trust_browser(id: i32) {
    if let Ok(mut v) = TRUSTED_BROWSERS.lock() {
        if !v.contains(&id) {
            v.push(id);
        }
    }
}

pub fn untrust_browser(id: i32) {
    if let Ok(mut v) = TRUSTED_BROWSERS.lock() {
        v.retain(|x| *x != id);
    }
}

fn is_trusted(id: i32) -> bool {
    TRUSTED_BROWSERS.lock().is_ok_and(|v| v.contains(&id))
}

/// What a page (or a typed `rimba://` address) gets instead of the interface. Settings is its
/// own trusted view (`settingsview.rs`), not a hole in this check.
const FORBIDDEN_PAGE: &str = "<!doctype html><meta charset=utf-8><title>Not available</title>\
<p style=\"font:16px system-ui;margin:3rem\">rimba:// pages belong to Rimba's own interface and cannot be opened in a tab.</p>";

/// The page with the chosen theme on `<html>`, so it paints in the right colours from its first
/// frame. `system` leaves it as it is (the tokens follow the system).
fn with_theme(bytes: Vec<u8>) -> Vec<u8> {
    let theme = crate::settingsview::theme();
    let mut attrs = String::new();
    if theme == "light" || theme == "dark" {
        attrs.push_str(&format!(" data-theme=\"{theme}\""));
    }
    // Monochrome is painted from the first frame too (Green is the tokens' default).
    if crate::settingsview::palette() == "mono" {
        attrs.push_str(" data-palette=\"mono\"");
    }
    if attrs.is_empty() {
        return bytes;
    }
    String::from_utf8_lossy(&bytes)
        .replacen("<html", &format!("<html{attrs}"), 1)
        .into_bytes()
}

wrap_scheme_handler_factory! {
    struct RimbaSchemeFactory;

    impl SchemeHandlerFactory {
        fn create(
            &self,
            browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _scheme_name: Option<&CefString>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let url = CefString::from(&request?.url()).to_string();
            let (path, query) = path_and_query(&url);

            // Web content gets nothing: neither the bridge nor the interface files.
            if !browser.is_some_and(|b| is_trusted(b.identifier())) {
                eprintln!("[bridge] refused a rimba:// request from an untrusted browser: {path}");
                return respond(403, "text/html", FORBIDDEN_PAGE.as_bytes().to_vec());
            }

            if let Some(cmd) = path.strip_prefix("_bridge/") {
                crate::bridge::handle(cmd, &query);
                return respond(200, "application/json", b"{\"ok\":true}".to_vec());
            }

            // A picture saved in the Box: only a stored file's own name, only for Rimba's views
            // (the check above), never a path.
            if let Some(name) = path.strip_prefix("_box/") {
                return match crate::box_store::resolve(name).and_then(|p| std::fs::read(p).ok()) {
                    Some(bytes) => respond(200, mime_for(name), bytes),
                    None => respond(404, "text/plain", b"not found".to_vec()),
                };
            }

            // The small picture of an open tab's page, for the Ctrl+Tab list (Rimba's views only).
            if let Some(tab) = path.strip_prefix("_thumb/") {
                return match crate::tabs::thumbs::picture(tab) {
                    Some(bytes) => respond(200, "image/jpeg", bytes),
                    None => respond(404, "text/plain", b"not found".to_vec()),
                };
            }

            let rel = if path.is_empty() { "index.html" } else { path.as_str() };
            if rel.contains("..") {
                return respond(404, "text/plain", b"not found".to_vec());
            }
            match std::fs::read(ui_root().join(rel)) {
                Ok(bytes) if rel == "index.html" => respond(200, mime_for(rel), with_theme(bytes)),
                Ok(bytes) => respond(200, mime_for(rel), bytes),
                Err(_) => respond(404, "text/plain", b"not found".to_vec()),
            }
        }
    }
}

/// Register the scheme handler. Call on the UI thread once the context is initialized.
pub fn register() {
    let mut factory = RimbaSchemeFactory::new();
    register_scheme_handler_factory(
        Some(&CefString::from(SCHEME)),
        Some(&CefString::from(HOST)),
        Some(&mut factory),
    );
}
