//! The command bar: a centred overlay window (route `#cmdbar`) opened with Ctrl+T (new tab) or
//! Ctrl+L (this tab). The window is created hidden at start and shown, not built, on each open.
//!
//! History lives in the SQLite database next to the tabs, on two worker threads with their own
//! connections: one records visits and titles, one searches. The UI thread only sends them
//! messages, so it never waits on the database. Each search carries the sequence number the bar
//! gave it and the answer carries it back, so the bar can drop an answer that is out of date.

use rimba_store::History;
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::messages::{self, CmdBox, CmdHit, CmdOpen, CmdResults, Empty};
use crate::views;

/// How many history rows the bar can show.
const HISTORY_ROWS: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Ctrl+T: what is chosen opens in a new tab.
    New,
    /// Ctrl+L: the field starts with this tab's address and the choice loads in this tab.
    Here,
}

fn debug() -> bool {
    std::env::var_os("RIMBA_DEBUG").is_some()
}

fn epoch_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ------------------------------------------------------------------ history workers

enum Write {
    Visit {
        url: String,
        title: String,
        typed: bool,
        at: i64,
    },
    Title {
        url: String,
        title: String,
    },
    Clear,
}

struct Query {
    q: String,
    seq: u32,
}

static WRITER: Mutex<Option<Sender<Write>>> = Mutex::new(None);
static READER: Mutex<Option<Sender<Query>>> = Mutex::new(None);

/// Start the two history threads on the database at `path` (already opened and migrated by the
/// tab store, on the UI thread). Without them the bar still works; it has no history rows.
pub fn start_history(path: &Path) {
    let (wtx, wrx) = channel::<Write>();
    let wpath = path.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("history-writer".into())
        .spawn(move || {
            let h = match History::writer(&wpath) {
                Ok(h) => h,
                Err(e) => return eprintln!("[history] cannot open for writing: {e}"),
            };
            let mut failed = false;
            for job in wrx {
                let result = match &job {
                    Write::Visit {
                        url,
                        title,
                        typed,
                        at,
                    } => h.record_visit(url, title, *typed, *at),
                    Write::Title { url, title } => h.set_title(url, title),
                    Write::Clear => h.clear(),
                };
                match result {
                    Ok(()) if debug() => match job {
                        Write::Visit { url, typed, .. } => {
                            eprintln!("[history] visit {url} typed={typed}")
                        }
                        Write::Title { url, title } => {
                            eprintln!("[history] title {url} = {title:?}")
                        }
                        Write::Clear => eprintln!("[history] cleared"),
                    },
                    Ok(()) => {}
                    // Only the first failure of a run is logged.
                    Err(e) if !failed => {
                        failed = true;
                        eprintln!("[history] cannot record: {e}");
                    }
                    Err(_) => {}
                }
            }
        });
    if spawned.is_ok() {
        *WRITER.lock().unwrap() = Some(wtx);
    }

    let (qtx, qrx) = channel::<Query>();
    let rpath = path.to_path_buf();
    let spawned = std::thread::Builder::new()
        .name("history-reader".into())
        .spawn(move || {
            let h = match History::reader(&rpath) {
                Ok(h) => h,
                Err(e) => return eprintln!("[history] cannot open for searching: {e}"),
            };
            // Debug only: answer every other query late, to check that a late answer never
            // replaces a newer one (g22).
            let delay_ms: u64 = std::env::var("RIMBA_CMD_DELAY_MS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            while let Ok(mut job) = qrx.recv() {
                // Keystrokes that came in while the last search ran: only the newest matters.
                while let Ok(newer) = qrx.try_recv() {
                    job = newer;
                }
                let started = Instant::now();
                let hits = h
                    .search(&job.q, HISTORY_ROWS, epoch_ms())
                    .unwrap_or_else(|e| {
                        eprintln!("[history] search failed: {e}");
                        Vec::new()
                    });
                if debug() {
                    eprintln!(
                        "[history] search seq={} {:?}: {} row(s) in {:.2} ms",
                        job.seq,
                        job.q,
                        hits.len(),
                        started.elapsed().as_secs_f64() * 1000.0
                    );
                }
                let json = messages::to_json(&CmdResults {
                    seq: job.seq,
                    history: hits
                        .into_iter()
                        .map(|x| CmdHit {
                            url: x.url,
                            title: x.title,
                            host: x.host,
                        })
                        .collect(),
                });
                let late = if delay_ms > 0 && job.seq % 2 == 0 {
                    delay_ms as i64
                } else {
                    0
                };
                crate::bridge::post_ui_delayed(late, move || {
                    if views::with_ui(|ui| ui.cmd_open) {
                        views::emit_cmd("cmd.results", &json);
                    }
                });
            }
        });
    if spawned.is_ok() {
        *READER.lock().unwrap() = Some(qtx);
    }
}

/// A page finished loading (any thread's caller may use this; the write happens on the worker).
pub fn record_visit(url: &str, title: &str, typed: bool) {
    if let Some(tx) = WRITER.lock().unwrap().as_ref() {
        let _ = tx.send(Write::Visit {
            url: url.to_string(),
            title: title.to_string(),
            typed,
            at: epoch_ms(),
        });
    }
}

/// Settings: delete all history (the worker does it, after the writes already queued).
pub fn clear_history() {
    if let Some(tx) = WRITER.lock().unwrap().as_ref() {
        let _ = tx.send(Write::Clear);
    }
}

/// The title of a page already recorded arrived or changed.
pub fn set_title(url: &str, title: &str) {
    if let Some(tx) = WRITER.lock().unwrap().as_ref() {
        let _ = tx.send(Write::Title {
            url: url.to_string(),
            title: title.to_string(),
        });
    }
}

// ------------------------------------------------------------------ the window

/// Show the bar, tell it what to start with, and give it the keyboard.
pub fn open(mode: Mode) {
    let started = Instant::now();
    if debug() {
        eprintln!("[timing] cmd.open requested at {} ms (epoch)", epoch_ms());
    }
    // This tab's address needs a tab: with none (the new-tab state) it is a new tab.
    let url = crate::tabs::active_url();
    let (mode, prefill) = match (mode, url) {
        (Mode::Here, Some(u)) => (Mode::Here, u),
        _ => (Mode::New, String::new()),
    };
    let ready = crate::panel::enabled(crate::panel::Kind::Cmd)
        || views::with_ui(|ui| ui.cmd_win.is_some() && ui.cmd.is_some());
    if !ready {
        return;
    }
    // Tell the page first: it renders while the window is being mapped.
    views::with_ui(|ui| ui.cmd_open = true);
    crate::tabs::emit_list();
    crate::favorites::emit(true);
    crate::box_store::emit_cmd();
    let pinned = views::with_ui(|ui| ui.pinned);
    // "Add to Favorites" is for a normal web page (not a favorite's own tab, not a new-tab state).
    let can_fav = crate::tabs::active_normal()
        .and_then(crate::tabs::normal_tab)
        .is_some_and(|(url, ..)| crate::tabs::linkable(&url));
    views::emit_cmd(
        "cmd.open",
        &messages::to_json(&CmdOpen {
            mode: if mode == Mode::New { "new" } else { "here" }.into(),
            prefill,
            pinned,
            can_fav,
            fav_in_bar: crate::settingsview::fav_in_bar(),
            engine: crate::settingsview::engine_name(),
        }),
    );
    // The window is shown when the page has rendered and reported its height (`size`), so the
    // first frame already has the right size. If that does not come, show it anyway.
    OPENED_AT.with(|o| o.set(Some(started)));
    views::with_ui(|ui| ui.cmd_pending = true);
    crate::bridge::post_ui_delayed(SHOW_FALLBACK_MS, || show_if_pending(true));
}

/// How long to wait for the page's first height before showing the window anyway.
const SHOW_FALLBACK_MS: i64 = 60;

thread_local! {
    static OPENED_AT: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

fn show_if_pending(fallback: bool) {
    let pending = views::with_ui(|ui| ui.cmd_open && std::mem::replace(&mut ui.cmd_pending, false));
    if !pending {
        return;
    }
    if !views::show_cmd() {
        views::with_ui(|ui| ui.cmd_open = false);
        return;
    }
    if debug() {
        let ms = OPENED_AT
            .with(|o| o.get())
            .map(|t| t.elapsed().as_secs_f64() * 1000.0);
        eprintln!(
            "[timing] cmd.open shown {:.1} ms after the request{}",
            ms.unwrap_or(0.0),
            if fallback {
                " (no height came: fallback)"
            } else {
                ""
            }
        );
    }
}

/// Hide the bar. `return_focus` gives the keyboard back to the page; it is false when the bar
/// closed because focus went elsewhere, or because what it did takes the keyboard itself.
pub fn close(return_focus: bool) {
    views::with_ui(|ui| ui.cmd_pending = false);
    let was_open = views::with_ui(|ui| std::mem::replace(&mut ui.cmd_open, false));
    if !was_open {
        return;
    }
    views::hide_cmd();
    views::emit_cmd("cmd.closed", &messages::to_json(&Empty {}));
    if return_focus {
        crate::tabs::refocus();
        crate::bridge::post_ui_delayed(80, crate::tabs::refocus);
    }
}

/// The page reported the height of its content.
pub fn size(h: i32) {
    views::with_ui(|ui| ui.cmd_h = h);
    if views::with_ui(|ui| ui.cmd_pending) {
        show_if_pending(false);
    } else {
        views::place_cmd_now();
    }
}

/// Text from the field was chosen as an address ("Go to") or a search.
pub fn go(text: &str, mode: Mode, typed: bool) {
    let text = text.trim();
    if text.is_empty() {
        return;
    }
    let url = crate::bridge::normalize_url(text);
    match mode {
        Mode::Here => {
            close(true);
            if typed {
                if let Some(id) = crate::tabs::active_id() {
                    crate::tabs::mark_typed(id);
                }
            }
            views::navigate(&url);
        }
        Mode::New => {
            close(false);
            let id = crate::tabs::open(&url, true, None);
            if typed {
                crate::tabs::mark_typed(id);
            }
        }
    }
}

/// A row of a history result was chosen: its address, not typed.
pub fn open_url(url: &str, mode: Mode) {
    go(url, mode, false);
}

/// An open tab was chosen: switch to it, in either mode.
pub fn tab(id: u32) {
    if crate::tabs::active_id() == Some(id) {
        close(true);
    } else {
        close(false);
        crate::tabs::activate(id);
    }
}

/// A favorite was chosen: show it (loaded as it was, or opened), in either mode.
pub fn fav(id: u32) {
    let shown = crate::tabs::fav_tab(id).is_some_and(|t| crate::tabs::active_id() == Some(t));
    close(shown);
    crate::favorites::open(id);
}

/// A saved thing was chosen: it opens the way it opens from the Box (a link or page as a tab, a
/// picture, quote or file in the Box on that card).
pub fn box_item(id: u32) {
    close(false);
    crate::box_store::open(id);
}

/// An action row: the same actions the shortcuts run.
pub fn action(name: &str) {
    use crate::tabs::Action;
    if name == "favorite" {
        close(true);
        return crate::favorites::add_current();
    }
    if name == "save" {
        close(true);
        return crate::box_store::save_page();
    }
    if name == "settings" {
        // Settings takes the keyboard itself.
        close(false);
        return crate::settingsview::open();
    }
    if name == "box" {
        // The Box takes the keyboard itself.
        close(false);
        return crate::boxview::open(None);
    }
    let action = match name {
        "reopen" => Action::Reopen,
        "pin" => Action::Pin,
        "find" => Action::Find,
        "zoom-in" => Action::ZoomIn,
        "zoom-out" => Action::ZoomOut,
        "zoom-reset" => Action::ZoomReset,
        other => return eprintln!("[cmdbar] unknown action: {other}"),
    };
    // Find hands the keyboard to the sidebar's find box; the rest give it back to the page.
    close(action != Action::Find && action != Action::Reopen);
    crate::tabs::run(action);
}

/// How many saved things the bar can show.
const BOX_ROWS: usize = 4;

/// A search for what was typed: the bar asks, the worker answers with `cmd.results`, and the Box
/// (searched here: a few hundred rows at most, a LIKE on them takes well under a millisecond
/// per thousand) with `cmd.box`.
pub fn query(q: &str, seq: u32) {
    let started = Instant::now();
    let items = crate::tabs::with_store(|s| {
        s.box_search(rimba_store::Shelf::All, q, BOX_ROWS)
            .unwrap_or_default()
    })
    .unwrap_or_default();
    if debug() {
        eprintln!(
            "[box] search seq={seq} {q:?}: {} row(s) in {:.2} ms",
            items.len(),
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
    views::emit_cmd(
        "cmd.box",
        &messages::to_json(&CmdBox {
            seq,
            items: items.iter().map(crate::box_store::info).collect(),
        }),
    );
    if let Some(tx) = READER.lock().unwrap().as_ref() {
        let _ = tx.send(Query {
            q: q.to_string(),
            seq,
        });
    } else {
        views::emit_cmd(
            "cmd.results",
            &messages::to_json(&CmdResults {
                seq,
                history: Vec::new(),
            }),
        );
    }
}
