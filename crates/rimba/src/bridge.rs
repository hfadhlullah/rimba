//! The contract between the Svelte interface and Rust.
//!
//! Only Rimba's own views (sidebar, drop zone, command bar, toast, hint, Box, Settings) may call it: the scheme handler refuses
//! any other browser (see `scheme.rs`).
//!
//! Interface to Rust: `fetch("rimba://ui/_bridge/<cmd>?<query>", { method: "POST" })`.
//! The scheme handler runs on a CEF IO thread, so the command is posted to the UI thread
//! before it touches any view.
//!
//! Rust to interface: `window.rimba.emit(name, data)` run in the target view's main frame
//! (see `views::emit`).
//!
//! The command list and the event payload types are in `messages.rs`.

use cef::*;
use std::sync::{Arc, Mutex};

wrap_task! {
    struct UiTask {
        job: Arc<Mutex<Option<Box<dyn FnOnce() + Send>>>>,
    }

    impl Task {
        fn execute(&self) {
            if let Some(job) = self.job.lock().unwrap().take() {
                job();
            }
        }
    }
}

/// Run `job` on the CEF UI thread.
pub fn post_ui(job: impl FnOnce() + Send + 'static) {
    let mut task = UiTask::new(Arc::new(Mutex::new(Some(Box::new(job)))));
    post_task(ThreadId::UI, Some(&mut task));
}

/// Run `job` on the CEF UI thread after `delay_ms`.
pub fn post_ui_delayed(delay_ms: i64, job: impl FnOnce() + Send + 'static) {
    let mut task = UiTask::new(Arc::new(Mutex::new(Some(Box::new(job)))));
    post_delayed_task(ThreadId::UI, Some(&mut task), delay_ms);
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => match u8::from_str_radix(&s[i + 1..i + 3], 16) {
                Ok(v) => {
                    out.push(v);
                    i += 2;
                }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

/// Entry from the scheme handler (any thread).
pub fn handle(cmd: &str, query: &str) {
    let cmd = cmd.to_string();
    let query = query.to_string();
    post_ui(move || dispatch(&cmd, &query));
}

fn dispatch(cmd: &str, query: &str) {
    use crate::views;
    if std::env::var_os("RIMBA_DEBUG").is_some() && !cmd.starts_with("window.drag") && cmd != "log"
    {
        // A dropped data: picture is in the query: log the start of it only.
        eprintln!(
            "[bridge] {cmd} {}",
            query.chars().take(200).collect::<String>()
        );
    }
    match cmd {
        // The sidebar's Back leaves the Box or Settings when one is open (the concept: "Leave the
        // Box with Esc, Back, or any tab"), else goes back in the page.
        "nav.back" => {
            if crate::boxview::is_open() {
                crate::boxview::close(true);
            } else if crate::settingsview::is_open() {
                crate::settingsview::close(true);
            } else {
                views::with_page_browser(|b| {
                    b.go_back();
                })
            }
        }
        "nav.forward" => views::with_page_browser(|b| {
            b.go_forward();
        }),
        "nav.reload" => views::with_page_browser(|b| b.reload()),
        "nav.stop" => views::with_page_browser(|b| b.stop_load()),
        "nav.go" => {
            if let Some(url) = param(query, "url") {
                views::navigate(&normalize_url(&url));
            }
        }
        // The pointer entered the sidebar's page. Over a panel that is (partly) out it keeps it
        // open; over a hidden one it is an edge reveal, which only the edge poll makes, after the
        // pointer rested there "Sidebar reveal" long (Settings).
        "sidebar.expand" => views::sidebar_entered(
            param(query, "ts")
                .and_then(|t| t.parse().ok())
                .unwrap_or(0.0),
        ),
        "sidebar.collapse" => views::set_sidebar_expanded(false, 0.0),
        "sidebar.pin" => views::set_pinned(param(query, "on").as_deref() == Some("1")),
        // The window buttons and the empty top row of the sidebar (frameless window).
        "window.min" => views::with_window(|w| w.minimize()),
        "window.max" => views::toggle_maximize(),
        "window.close" => crate::tabs::quit(),
        "window.move" => crate::xsurface::wm_move_resize(views::main_xid(), 8),
        "sidebar.hold" => views::set_hold(param(query, "on").as_deref() == Some("1")),
        "sidebar.ready" => views::sidebar_ready(),
        "shelf.slot" => {
            let n = |k: &str| {
                param(query, k)
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(0)
            };
            let (dx, dy) = crate::panel::page_shift(crate::panel::Kind::Sidebar);
            let px = views::px;
            let slot = (px(n("x") - dx), px(n("y") - dy), px(n("w")), px(n("h")));
            views::with_ui(|ui| ui.shelf_slot = Some(slot));
        }
        // A drag started in the sidebar is on: Esc (which goes to the page's window) cancels it.
        "drag.hold" => {
            let on = param(query, "on").as_deref() == Some("1");
            views::with_ui(|ui| ui.drag_active = on);
        }
        "tabs.rect" => {
            let n = |k: &str| {
                param(query, k)
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(0)
            };
            let (dx, dy) = crate::panel::page_shift(crate::panel::Kind::Sidebar);
            let px = views::px;
            let rect = (px(n("x") - dx), px(n("y") - dy), px(n("w")), px(n("h")));
            views::with_ui(|ui| ui.tabs_rect = Some(rect));
        }
        "ui.dark" => {
            let reduce = param(query, "reduce").as_deref() == Some("1");
            views::with_ui(|ui| ui.reduce_motion = reduce);
            views::set_dark(param(query, "on").as_deref() == Some("1"));
        }
        "toast.size" => {
            if let Some(w) = param(query, "w").and_then(|v| v.parse().ok()) {
                views::set_toast_width(w);
            }
        }
        "drag.chip" => {
            let n = |k: &str| {
                param(query, k)
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(0.0) as i32
            };
            if param(query, "end").as_deref() == Some("1") {
                crate::flyer::chip_end();
            } else {
                crate::flyer::chip(
                    param(query, "id").and_then(|v| v.parse().ok()).unwrap_or(0),
                    n("x"),
                    n("y"),
                );
            }
        }
        "drag.out" | "drag.in" | "drag.end" => {
            let n = |k: &str| {
                param(query, k)
                    .and_then(|v| v.parse::<f64>().ok())
                    .unwrap_or(0.0) as i32
            };
            match cmd {
                "drag.out" => crate::flyer::out(
                    &param(query, "kind").unwrap_or_default(),
                    param(query, "id").and_then(|v| v.parse().ok()).unwrap_or(0),
                    n("x"),
                    n("y"),
                    n("sx"),
                    n("sy"),
                ),
                "drag.in" => crate::flyer::back_in(),
                _ => crate::flyer::end(
                    n("x"),
                    n("y"),
                    param(query, "cancel").as_deref() == Some("1"),
                ),
            }
        }
        "drop.ready" => views::drop_ready(),
        "drop.show" => views::set_drop_visible(true),
        "drop.hide" => views::set_drop_visible(false),
        "drop.item" => crate::drop::received(
            &param(query, "kind").unwrap_or_default(),
            &param(query, "data").unwrap_or_default(),
            &param(query, "title").unwrap_or_default(),
            &param(query, "names").unwrap_or_default(),
        ),
        "box.open" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::box_store::open(id);
            }
        }
        "box.show" => crate::box_store::show(),
        "box.close" => crate::boxview::close(param(query, "back").as_deref() != Some("0")),
        "box.query" => crate::boxview::query(
            &param(query, "cat").unwrap_or_default(),
            &param(query, "q").unwrap_or_default(),
            param(query, "limit")
                .and_then(|v| v.parse().ok())
                .unwrap_or(crate::boxview::PAGE),
            param(query, "seq")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
            param(query, "focus").and_then(|v| v.parse().ok()),
        ),
        "box.move" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                // 0 is Unsorted.
                let to = param(query, "to")
                    .and_then(|v| v.parse::<u32>().ok())
                    .filter(|c| *c != 0);
                crate::box_store::move_item(id, to);
            }
        }
        "box.remove" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::box_store::remove(id);
            }
        }
        "box.file" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::box_store::open_file(id);
            }
        }
        "box.tab" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::box_store::open_as_tab(id);
            }
        }
        "box.newcol" => crate::box_store::create_collection(
            &param(query, "name").unwrap_or_default(),
            param(query, "item").and_then(|v| v.parse().ok()),
        ),
        "box.rename" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::box_store::rename_collection(id, &param(query, "name").unwrap_or_default());
            }
        }
        "box.delcol" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::box_store::delete_collection(id);
            }
        }
        "shelf.collapse" => {
            crate::box_store::set_shelf_collapsed(param(query, "on").as_deref() == Some("1"))
        }
        "settings.get" => crate::settingsview::get(),
        "settings.open" => crate::settingsview::open(),
        "settings.close" => {
            crate::settingsview::close(param(query, "back").as_deref() != Some("0"))
        }
        "settings.set" => crate::settingsview::set(
            &param(query, "key").unwrap_or_default(),
            &param(query, "value").unwrap_or_default(),
        ),
        "settings.allow_add" => {
            crate::settingsview::allow_add(&param(query, "host").unwrap_or_default())
        }
        "settings.allow_remove" => {
            crate::settingsview::allow_remove(&param(query, "host").unwrap_or_default())
        }
        "settings.scan" => crate::settingsview::scan(),
        "settings.import" => {
            crate::settingsview::import(&param(query, "browser").unwrap_or_default())
        }
        "settings.clear" => crate::settingsview::clear(&param(query, "what").unwrap_or_default()),
        "update.get" => crate::update::emit(),
        "update.check" => crate::update::check(),
        "update.download" => crate::update::download(),
        "update.cancel" => crate::update::cancel(),
        "update.install" => crate::update::install(),
        "update.page" => crate::update::page(),
        "hint.save" => crate::hint::save(),
        "hint.hold" => crate::hint::hold(),
        "hint.leave" => crate::hint::leave(),
        "hint.ready" => {}
        "tab.new" => crate::tabs::run(crate::tabs::Action::NewTab),
        "tab.open" => {
            if let Some(url) = param(query, "url") {
                crate::tabs::open(&normalize_url(&url), true, None);
            }
        }
        "tab.close" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse::<u32>().ok()) {
                if id == crate::settingsview::TAB_ID {
                    crate::settingsview::close(true);
                } else {
                    crate::tabs::close(id);
                }
            }
        }
        "tab.activate" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                if id == crate::settingsview::TAB_ID {
                    eprintln!("[settings] tab row clicked");
                    crate::settingsview::open();
                } else {
                    crate::tabs::activate(id);
                }
            }
        }
        "tab.move" => {
            if let (Some(id), Some(to)) = (
                param(query, "id").and_then(|v| v.parse().ok()),
                param(query, "to").and_then(|v| v.parse().ok()),
            ) {
                crate::tabs::move_to(id, to);
            }
        }
        "tab.mute" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::tabs::set_muted(id, param(query, "on").as_deref() != Some("0"));
            }
        }
        "tab.window" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::tabs::new_window(None, Some(id));
            }
        }
        "window.new" => {
            crate::tabs::new_window(None, None);
        }
        "tab.unsplit" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::tabs::unsplit(id);
            }
        }
        "tab.reopen" => crate::tabs::reopen_closed(),
        "cmd.open" => crate::cmdbar::open(mode_of(query)),
        "cmd.query" => crate::cmdbar::query(
            &param(query, "q").unwrap_or_default(),
            param(query, "seq")
                .and_then(|v| v.parse().ok())
                .unwrap_or(0),
        ),
        "cmd.go" => crate::cmdbar::go(
            &param(query, "url").unwrap_or_default(),
            mode_of(query),
            param(query, "typed").as_deref() == Some("1"),
        ),
        "cmd.history" => {
            crate::cmdbar::open_url(&param(query, "url").unwrap_or_default(), mode_of(query))
        }
        "cmd.tab" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::cmdbar::tab(id);
            }
        }
        "cmd.fav" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::cmdbar::fav(id);
            }
        }
        "cmd.box" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::cmdbar::box_item(id);
            }
        }
        "cmd.action" => crate::cmdbar::action(&param(query, "name").unwrap_or_default()),
        "cmd.close" => crate::cmdbar::close(param(query, "back").as_deref() != Some("0")),
        "cmd.size" => {
            if let Some(h) = param(query, "h").and_then(|v| v.parse().ok()) {
                crate::cmdbar::size(h);
            }
        }
        "cmd.ready" => {}
        "cmd.predict" => crate::cmdbar::predict(
            &param(query, "url").unwrap_or_default(),
            &param(query, "q").unwrap_or_default(),
            mode_of(query),
        ),
        "fav.open" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::favorites::open(id);
            }
        }
        "fav.remove" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::favorites::remove(id);
            }
        }
        "fav.move" => {
            if let (Some(id), Some(to)) = (
                param(query, "id").and_then(|v| v.parse().ok()),
                param(query, "to").and_then(|v| v.parse().ok()),
            ) {
                crate::favorites::move_to(id, to);
            }
        }
        "fav.promote" => {
            if let (Some(tab), Some(at)) = (
                param(query, "tab").and_then(|v| v.parse().ok()),
                param(query, "at").and_then(|v| v.parse().ok()),
            ) {
                crate::favorites::promote(tab, at);
            }
        }
        "fav.demote" => {
            if let (Some(id), Some(at)) = (
                param(query, "id").and_then(|v| v.parse().ok()),
                param(query, "at").and_then(|v| v.parse().ok()),
            ) {
                crate::favorites::demote(id, at);
            }
        }
        "fav.mute" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::favorites::set_muted(id, param(query, "on").as_deref() != Some("0"));
            }
        }
        "space.new" => {
            crate::tabs::spaces::create(&param(query, "name").unwrap_or_default());
        }
        "space.go" | "space.delete" | "space.rename" | "tab.rename" | "tab.space" | "fav.space"
        | "switcher.pick" => {
            let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) else {
                return;
            };
            let name = param(query, "name").unwrap_or_default();
            let to = param(query, "to").and_then(|v| v.parse().ok()).unwrap_or(0);
            match cmd {
                "space.go" => crate::tabs::spaces::go(id),
                "space.delete" => crate::tabs::spaces::delete(id),
                "space.rename" => crate::tabs::spaces::rename(id, &name),
                "tab.rename" => crate::tabs::spaces::rename_tab(id, &name),
                "tab.space" => crate::tabs::spaces::move_tab(id, to),
                "fav.space" => crate::favorites::change_space(id, to),
                _ => crate::tabs::switcher::commit(Some(id)),
            }
        }
        // A name is being typed in the sidebar: it stays out and has the keyboard until it ends.
        "sidebar.edit" => {
            let on = param(query, "on").as_deref() == Some("1");
            views::set_hold(on);
            if on {
                crate::panel::when_mapped(crate::panel::Kind::Sidebar, || {
                    crate::panel::focus(crate::panel::Kind::Sidebar)
                });
            } else {
                crate::tabs::refocus();
            }
        }
        "fav.add" => crate::favorites::add_current(),
        "fav.sethome" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::favorites::set_home(id);
            }
        }
        "toast.undo" => crate::toast::undo(),
        "toast.hide" => crate::toast::hide(),
        "find.start" => crate::essentials::find_start(&param(query, "text").unwrap_or_default()),
        "find.next" => crate::essentials::find_step(true),
        "find.prev" => crate::essentials::find_step(false),
        "find.stop" => crate::essentials::find_stop(),
        "download.show" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::downloads::show(id);
            }
        }
        "download.open" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::downloads::open(id);
            }
        }
        "download.stop" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::downloads::stop(id);
            }
        }
        "download.trash" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::downloads::trash(id);
            }
        }
        "download.forget" => {
            if let Some(id) = param(query, "id").and_then(|v| v.parse().ok()) {
                crate::downloads::forget(id);
            }
        }
        "download.folder" => crate::downloads::open_folder(),
        "downloads.seen" => crate::downloads::seen(),
        "ext.popup" => crate::extensions::open_popup(),
        "vault.state" => {
            crate::vault_server::close_signups_if_needed();
            crate::extensions::vault_state();
            // The local vault's accounts and backup age, as Settings shows them.
            crate::settingsview::emit_state();
        }
        "vault.export" => crate::vault_server::export_ask(),
        "vault.signup" => {
            crate::vault_server::open_signup_window();
            crate::settingsview::emit_state();
        }
        "vault.export_to" => {
            if let Some(f) = param(query, "folder") {
                crate::vault_server::export_to(&f);
            }
        }
        "vault.lock" => crate::extensions::vault_lock(),
        "vault.fill" => crate::extensions::vault_fill(param(query, "on").as_deref() == Some("1")),
        "vault.open" => {
            let view = param(query, "view").unwrap_or_default();
            if matches!(view.as_str(), "" | "vault" | "generator") {
                crate::extensions::open_popup_at(&view);
            }
        }
        "ext.set" => {
            if let Some(key) = param(query, "key") {
                crate::extensions::set_on(&key, param(query, "on").as_deref() == Some("1"));
                crate::settingsview::get();
            }
        }
        "menu.pick" => {
            if let Some(seq) = param(query, "seq").and_then(|v| v.parse().ok()) {
                crate::page_menu::pick(
                    seq,
                    &param(query, "id").unwrap_or_default(),
                    param(query, "copied").as_deref() == Some("1"),
                );
            }
        }
        "menu.size" => {
            let n = |k| param(query, k).and_then(|v| v.parse().ok());
            if let (Some(seq), Some(w), Some(h)) = (n("seq"), n("w"), n("h")) {
                crate::page_menu::size(seq as u32, w, h);
            }
        }
        "menu.close" => crate::page_menu::close(),
        "log" => eprintln!("[ui] {}", param(query, "msg").unwrap_or_default()),
        other => eprintln!("[bridge] unknown command: {other}"),
    }
}

fn mode_of(query: &str) -> crate::cmdbar::Mode {
    if param(query, "mode").as_deref() == Some("here") {
        crate::cmdbar::Mode::Here
    } else {
        crate::cmdbar::Mode::New
    }
}

/// Turn what the user typed into a URL: keep schemes, add https for hosts, else search.
pub fn normalize_url(input: &str) -> String {
    let t = input.trim();
    if t.contains("://") || t.starts_with("about:") || t.starts_with("data:") {
        t.to_string()
    } else if !t.contains(' ') && (t.contains('.') || t.starts_with("localhost")) {
        format!("https://{t}")
    } else {
        let q = CefString::from(&uriencode(Some(&CefString::from(t)), 0)).to_string();
        crate::settingsview::search_url(&q)
    }
}
