use rimba_adblock::{Blocker, Decision, kind_for};

const LIST: &str = "\
! test list in EasyList syntax
||ads.example-ads.net^
||tracker.example-track.com^$third-party
/banner/ads/*$image
@@||ads.example-ads.net/allowed.js^
";

fn blocker() -> Blocker {
    Blocker::from_lists([LIST])
}

#[test]
fn blocks_known_ad_hosts() {
    let b = blocker();
    assert_eq!(
        b.check(
            "https://ads.example-ads.net/x.js",
            "https://news.test/",
            "script"
        ),
        Decision::Block
    );
    assert_eq!(
        b.check(
            "https://cdn.test/banner/ads/top.png",
            "https://news.test/",
            "image"
        ),
        Decision::Block
    );
}

#[test]
fn lets_ordinary_requests_through() {
    let b = blocker();
    assert_eq!(
        b.check(
            "https://news.test/article.html",
            "https://news.test/",
            "document"
        ),
        Decision::Allow
    );
    assert_eq!(
        b.check("https://cdn.test/app.js", "https://news.test/", "script"),
        Decision::Allow
    );
}

#[test]
fn exception_rules_win() {
    let b = blocker();
    assert_eq!(
        b.check(
            "https://ads.example-ads.net/allowed.js",
            "https://news.test/",
            "script"
        ),
        Decision::Allow
    );
}

#[test]
fn third_party_option_is_respected() {
    let b = blocker();
    assert_eq!(
        b.check(
            "https://tracker.example-track.com/p.gif",
            "https://news.test/",
            "image"
        ),
        Decision::Block
    );
    assert_eq!(
        b.check(
            "https://tracker.example-track.com/p.gif",
            "https://tracker.example-track.com/",
            "image"
        ),
        Decision::Allow
    );
}

#[test]
fn counts_blocked_requests_and_maps_kinds() {
    let b = blocker();
    b.check(
        "https://ads.example-ads.net/a",
        "https://news.test/",
        "script",
    );
    b.check("https://news.test/", "https://news.test/", "document");
    assert_eq!((b.checked(), b.blocked()), (2, 1));
    assert_eq!(kind_for("SCRIPT"), "script");
    assert_eq!(kind_for("XHR"), "xmlhttprequest");
    assert_eq!(kind_for("MAIN_FRAME"), "document");
}
