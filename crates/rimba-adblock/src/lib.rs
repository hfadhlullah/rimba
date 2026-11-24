//! Network ad blocking for Rimba.
//!
//! Wraps Brave's `adblock` engine: build it once from filter list text, then ask it about
//! every request before the request leaves. Network blocking only; cosmetic filtering is
//! a later phase.

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use std::sync::atomic::{AtomicU64, Ordering};

/// The decision for one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Block,
    Allow,
}

/// A ready engine plus counters. `Send + Sync`: CEF asks from its IO thread.
pub struct Blocker {
    engine: Engine,
    checked: AtomicU64,
    blocked: AtomicU64,
}

impl Blocker {
    /// Build an engine from filter list text (EasyList format), one string per list.
    pub fn from_lists<I, S>(lists: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let mut set = FilterSet::new(false);
        for text in lists {
            set.add_filter_list(text.into(), ParseOptions::default());
        }
        Self {
            engine: Engine::new_with_filter_set(set),
            checked: AtomicU64::new(0),
            blocked: AtomicU64::new(0),
        }
    }

    /// Check one request. `kind` is the filter-list resource type: `script`, `image`,
    /// `stylesheet`, `xmlhttprequest`, `subdocument`, `media`, `font`, `ping`, `other`.
    /// A URL the engine cannot parse is allowed.
    pub fn check(&self, url: &str, source_url: &str, kind: &str) -> Decision {
        self.checked.fetch_add(1, Ordering::Relaxed);
        let Ok(request) = Request::new(url, source_url, kind, "GET") else {
            return Decision::Allow;
        };
        let result = self.engine.check_network_request(&request);
        if result.important || (result.filter.is_some() && result.exception.is_none()) {
            self.blocked.fetch_add(1, Ordering::Relaxed);
            Decision::Block
        } else {
            Decision::Allow
        }
    }

    pub fn blocked(&self) -> u64 {
        self.blocked.load(Ordering::Relaxed)
    }

    pub fn checked(&self) -> u64 {
        self.checked.load(Ordering::Relaxed)
    }
}

/// Map a CEF `ResourceType` name to the filter-list type word.
pub fn kind_for(resource_type: &str) -> &'static str {
    match resource_type {
        "MAIN_FRAME" => "document",
        "SUB_FRAME" => "subdocument",
        "STYLESHEET" => "stylesheet",
        "SCRIPT" | "WORKER" | "SHARED_WORKER" | "SERVICE_WORKER" => "script",
        "IMAGE" | "FAVICON" => "image",
        "FONT_RESOURCE" => "font",
        "MEDIA" => "media",
        "OBJECT" | "PLUGIN_RESOURCE" => "object",
        "XHR" | "PREFETCH" => "xmlhttprequest",
        "PING" | "CSP_REPORT" => "ping",
        _ => "other",
    }
}
