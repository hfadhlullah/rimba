//! Network ad blocking for Rimba.
//!
//! Wraps Brave's `adblock` engine: build it once from filter list text, then ask it about
//! every request before the request leaves, and ask it which elements of a page to hide
//! (cosmetic filtering: the boxes blocked ads leave behind).

use adblock::Engine;
use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use std::collections::HashSet;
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

    /// What to hide on the page at `url`: its site-specific selectors as one style sheet, the
    /// names exempt from generic rules, and whether generic rules apply at all (a `$generichide`
    /// exception turns them off). Scriptlets and procedural filters are not run.
    pub fn page_cosmetics(&self, url: &str) -> PageCosmetics {
        let r = self.engine.url_cosmetic_resources(url);
        PageCosmetics {
            css: style_for(r.hide_selectors.iter()),
            exceptions: r.exceptions,
            generic: !r.generichide,
        }
    }

    /// Generic hiding for the class and id names a page uses: a style sheet, empty when none of
    /// them match. `exceptions` from `page_cosmetics`.
    pub fn generic_css(
        &self,
        classes: &[String],
        ids: &[String],
        exceptions: &HashSet<String>,
    ) -> String {
        let sel = self
            .engine
            .hidden_class_id_selectors(classes, ids, exceptions);
        style_for(sel.iter())
    }

    /// The engine as bytes (adblock's own format), to start from next time without parsing the
    /// lists again (`from_bytes`).
    pub fn to_bytes(&self) -> Vec<u8> {
        self.engine.serialize()
    }

    /// An engine saved by `to_bytes`. None when the bytes are corrupt, truncated or from another
    /// adblock version (its checksum and format version say so): build from the lists then.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut engine = Engine::default();
        engine.deserialize(bytes).ok()?;
        Some(Self {
            engine,
            checked: AtomicU64::new(0),
            blocked: AtomicU64::new(0),
        })
    }

    pub fn blocked(&self) -> u64 {
        self.blocked.load(Ordering::Relaxed)
    }

    pub fn checked(&self) -> u64 {
        self.checked.load(Ordering::Relaxed)
    }
}

/// A page's cosmetic filtering (`Blocker::page_cosmetics`).
pub struct PageCosmetics {
    /// `sel, sel { display: none !important }`; empty when nothing is hidden.
    pub css: String,
    pub exceptions: HashSet<String>,
    /// Generic rules apply: ask `generic_css` with the page's class and id names.
    pub generic: bool,
}

/// One style sheet hiding every selector, in groups of 200 so one bad selector (which makes the
/// browser drop its whole rule) costs only its group.
fn style_for<'a>(sel: impl Iterator<Item = &'a String>) -> String {
    let v: Vec<&str> = sel
        .map(String::as_str)
        .filter(|s| !s.is_empty() && !s.contains('{') && !s.contains('}') && !s.contains("</"))
        .collect();
    let mut out = String::new();
    for chunk in v.chunks(200) {
        out.push_str(&chunk.join(","));
        out.push_str("{display:none!important}\n");
    }
    out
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

#[cfg(test)]
mod cache_tests {
    use super::*;

    const LIST: &str = "||ads.example.com^\n##.ad-box\n";

    #[test]
    fn a_saved_engine_blocks_the_same() {
        let b = Blocker::from_lists([LIST]);
        let back = Blocker::from_bytes(&b.to_bytes()).expect("deserialize");
        for x in [&b, &back] {
            assert_eq!(
                x.check(
                    "https://ads.example.com/x.js",
                    "https://site.example/",
                    "script"
                ),
                Decision::Block
            );
            assert_eq!(
                x.check(
                    "https://site.example/app.js",
                    "https://site.example/",
                    "script"
                ),
                Decision::Allow
            );
        }
    }

    #[test]
    fn corrupt_bytes_are_refused() {
        let mut bytes = Blocker::from_lists([LIST]).to_bytes();
        let n = bytes.len();
        bytes.truncate(n / 2);
        assert!(Blocker::from_bytes(&bytes).is_none());
        assert!(Blocker::from_bytes(b"not an engine").is_none());
    }
}

#[cfg(test)]
mod cosmetic_tests {
    use super::*;

    #[test]
    fn site_and_generic_rules() {
        let b = Blocker::from_lists(["site.example##.promo\n##.ad-box\n###sponsor\n"]);
        let p = b.page_cosmetics("https://site.example/a");
        assert!(
            p.css.contains(".promo") && p.css.contains("display:none"),
            "{}",
            p.css
        );
        assert!(p.generic);
        let other = b.page_cosmetics("https://other.example/");
        assert!(!other.css.contains(".promo"));
        let g = b.generic_css(
            &["ad-box".into(), "content".into()],
            &["sponsor".into()],
            &p.exceptions,
        );
        assert!(g.contains(".ad-box"), "{g}");
        assert!(g.contains("#sponsor"), "{g}");
        assert!(
            b.generic_css(&["content".into()], &[], &p.exceptions)
                .is_empty()
        );
    }

    #[test]
    fn generichide_turns_generic_rules_off() {
        let b = Blocker::from_lists(["##.ad-box\n@@||safe.example^$generichide\n"]);
        assert!(!b.page_cosmetics("https://safe.example/").generic);
        assert!(b.page_cosmetics("https://site.example/").generic);
    }
}
