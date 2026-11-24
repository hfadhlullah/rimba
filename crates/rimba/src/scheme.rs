//! `rimba://ui/...`: serves the built Svelte interface from the `ui/` folder next to the
//! executable, and receives bridge calls from the interface at `rimba://ui/_bridge/<cmd>`.

use cef::wrapper::stream_resource_handler::StreamResourceHandler;
use cef::*;
use std::path::PathBuf;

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
    let text = if status == 200 { "OK" } else { "Not Found" };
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

wrap_scheme_handler_factory! {
    struct RimbaSchemeFactory;

    impl SchemeHandlerFactory {
        fn create(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _scheme_name: Option<&CefString>,
            request: Option<&mut Request>,
        ) -> Option<ResourceHandler> {
            let url = CefString::from(&request?.url()).to_string();
            let (path, query) = path_and_query(&url);

            if let Some(cmd) = path.strip_prefix("_bridge/") {
                crate::bridge::handle(cmd, &query);
                return respond(200, "application/json", b"{\"ok\":true}".to_vec());
            }

            let rel = if path.is_empty() { "index.html" } else { path.as_str() };
            if rel.contains("..") {
                return respond(404, "text/plain", b"not found".to_vec());
            }
            match std::fs::read(ui_root().join(rel)) {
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
