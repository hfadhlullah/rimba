//! Rimba Vault, Local: a Vaultwarden server (an open-source server for Bitwarden apps) that Rimba
//! runs for itself on this PC, so the vault never leaves it.
//!
//! - Its folder is `~/.local/share/rimba/vault/` (0700): `tls/` with a certificate for 127.0.0.1
//!   that Rimba makes for itself (key 0600), `data/` (Vaultwarden's database, keys and
//!   attachments), `rimba.json` (port, the certificate's key hash, last backup).
//! - Only Rimba trusts that certificate: its key hash goes to Chromium as
//!   `--ignore-certificate-errors-spki-list` (app.rs), which trusts that one key in this process
//!   and nowhere else (no system or NSS store is touched). Chromium reads the switch at start, so
//!   the certificate is made at Rimba's first start, before the engine starts (main.rs).
//! - The server listens on 127.0.0.1 only, runs while Storage is Local, dies with Rimba
//!   (`PR_SET_PDEATHSIG`; a job object on Windows) and is stopped at quit. Signups are open only while it has no account.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

static CHILD: Mutex<Option<Child>> = Mutex::new(None);

/// What Rimba keeps about the server in `rimba.json`.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Conf {
    pub port: u16,
    /// base64(SHA-256(the certificate's SubjectPublicKeyInfo)).
    pub spki: String,
    /// Seconds since the epoch of the last Export backup (0: never).
    #[serde(default)]
    pub last_backup: u64,
    /// The day (epoch days) the backup reminder was last shown.
    #[serde(default)]
    pub last_reminder: u64,
    /// Until when (epoch seconds) a first account may sign up. Signups are open only in this
    /// window and only while the vault has no account, so another user of this PC cannot take
    /// the empty server first (it listens on 127.0.0.1, which every local user can reach).
    #[serde(default)]
    pub signup_until: u64,
}

pub fn dir() -> PathBuf {
    crate::app::data_dir().join("vault")
}

fn conf_path() -> PathBuf {
    dir().join("rimba.json")
}

pub fn conf() -> Option<Conf> {
    std::fs::read_to_string(conf_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
}

fn save_conf(c: &Conf) -> Result<(), String> {
    let text = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
    write_private(&conf_path(), text.as_bytes())
}

const SERVER: &str = if cfg!(windows) {
    "vaultwarden.exe"
} else {
    "vaultwarden"
};

/// Vaultwarden, shipped next to the binary (`just build`, tools/windows/build.ps1).
pub fn binary() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("vaultwarden").join(SERVER)))
        .filter(|p| p.is_file())
}

/// Local can be chosen: the bundle has the server.
pub fn available() -> bool {
    binary().is_some()
}

fn mkdir_private(d: &Path) -> Result<(), String> {
    rimba_store::private_dir(d).map_err(|e| format!("{}: {e}", d.display()))
}

fn write_private(p: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = p.with_extension("new");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options
        .open(&tmp)
        .map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(bytes).map_err(|e| e.to_string())?;
    drop(f);
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
}

/// A free TCP port on 127.0.0.1 (asked from the system, then released).
fn free_port() -> Result<u16, String> {
    let l = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    l.local_addr().map(|a| a.port()).map_err(|e| e.to_string())
}

fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The certificate, its key and the port, made once at Rimba's first start (before the engine
/// starts, so the pin is on its command line). Cheap (one P-256 key); nothing listens until
/// Local is chosen.
pub fn ensure_identity() -> Option<Conf> {
    if let Some(c) = conf().filter(|c| c.port != 0 && !c.spki.is_empty()) {
        if dir().join("tls/cert.pem").is_file() && dir().join("tls/key.pem").is_file() {
            return Some(c);
        }
    }
    let made = (|| -> Result<Conf, String> {
        mkdir_private(&dir())?;
        mkdir_private(&dir().join("tls"))?;
        let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
        let mut params =
            rcgen::CertificateParams::new(Vec::<String>::new()).map_err(|e| e.to_string())?;
        params.subject_alt_names = vec![rcgen::SanType::IpAddress(std::net::IpAddr::V4(
            std::net::Ipv4Addr::LOCALHOST,
        ))];
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "Rimba Vault (this PC)");
        params.not_after = rcgen::date_time_ymd(2100, 1, 1);
        let cert = params.self_signed(&key).map_err(|e| e.to_string())?;
        use sha2::Digest;
        let spki = base64(&sha2::Sha256::digest(key.public_key_der()));
        write_private(&dir().join("tls/key.pem"), key.serialize_pem().as_bytes())?;
        write_private(&dir().join("tls/cert.pem"), cert.pem().as_bytes())?;
        let c = Conf {
            port: free_port()?,
            spki,
            last_backup: conf().map_or(0, |c| c.last_backup),
            last_reminder: 0,
            signup_until: conf().map_or(0, |c| c.signup_until),
        };
        save_conf(&c)?;
        Ok(c)
    })();
    match made {
        Ok(c) => {
            eprintln!("[vault] local identity made (port {})", c.port);
            Some(c)
        }
        Err(e) => {
            eprintln!("[vault] cannot make the local identity: {e}");
            None
        }
    }
}

/// The local server's address, as Rimba Vault is pointed at it.
pub fn base_url() -> Option<String> {
    conf().map(|c| format!("https://127.0.0.1:{}", c.port))
}

fn db_path() -> PathBuf {
    dir().join("data").join("db.sqlite3")
}

/// How many accounts the local vault has.
pub fn users() -> i64 {
    rimba_store::vault_db::users(&db_path()).unwrap_or(0)
}

/// Start the server (Storage is Local). Nothing when it is already running or not shipped.
pub fn start() {
    start_inner();
    watch_signups_once();
}

/// A signup watcher is running (reset when the server stops, so a later start watches again).
static WATCHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn watch_signups_once() {
    use std::sync::atomic::Ordering;
    if users() == 0 && !WATCHING.swap(true, Ordering::Relaxed) {
        watch_signups();
    }
}

/// How long a first account may sign up after Local is chosen (or Settings allows it again).
const SIGNUP_WINDOW_SECS: u64 = 15 * 60;

/// Open the signup window for the first account (Local just chosen, or Settings' "Allow
/// sign-up"). Nothing once the vault has an account.
pub fn open_signup_window() {
    if users() > 0 {
        return;
    }
    if let Some(mut c) = conf() {
        c.signup_until = now() + SIGNUP_WINDOW_SECS;
        let _ = save_conf(&c);
    }
    if running() {
        stop();
    }
    start();
}

/// Signups are open now: no account yet and inside the window.
pub fn signups_open() -> bool {
    users() == 0 && conf().is_some_and(|c| now() < c.signup_until)
}

fn start_inner() {
    let Some(bin) = binary() else {
        return eprintln!("[vault] Local: no server in this bundle");
    };
    let Some(mut c) = ensure_identity() else {
        return;
    };
    let mut child = CHILD.lock().unwrap();
    if let Some(ch) = child.as_mut() {
        if matches!(ch.try_wait(), Ok(None)) {
            return;
        }
    }
    if mkdir_private(&dir().join("data")).is_err() {
        return;
    }
    // Another program took the port since it was picked: take a new one and point Rimba Vault at
    // it (the certificate is for 127.0.0.1, any port; the pin is the key, not the port).
    if std::net::TcpListener::bind(("127.0.0.1", c.port)).is_err() {
        if let Ok(p) = free_port() {
            eprintln!("[vault] port {} is taken: moving to {p}", c.port);
            c.port = p;
            let _ = save_conf(&c);
            let base = format!("https://127.0.0.1:{p}");
            crate::bridge::post_ui(move || crate::extensions::vault_point(Some(base)));
        }
    }
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir().join("server.log"))
        .ok();
    let signups = signups_open();
    // The value is TOML, where a backslash in quotes begins an escape; Windows takes slashes too.
    let tls = |name: &str| {
        let p = dir().join("tls").join(name).to_string_lossy().into_owned();
        if cfg!(windows) {
            p.replace('\\', "/")
        } else {
            p
        }
    };
    let mut cmd = Command::new(&bin);
    cmd.current_dir(dir()).env_clear();
    // Without these Windows gives a program no sockets and no temporary files.
    #[cfg(windows)]
    for name in ["SystemRoot", "TEMP", "TMP"] {
        if let Some(v) = std::env::var_os(name) {
            cmd.env(name, v);
        }
    }
    cmd.env("ROCKET_ADDRESS", "127.0.0.1")
        .env("ROCKET_PORT", c.port.to_string())
        .env(
            "ROCKET_TLS",
            format!(
                "{{certs=\"{}\",key=\"{}\"}}",
                tls("cert.pem"),
                tls("key.pem")
            ),
        )
        .env("DATA_FOLDER", dir().join("data"))
        .env("WEB_VAULT_ENABLED", "false")
        .env("SIGNUPS_ALLOWED", if signups { "true" } else { "false" })
        .env("INVITATIONS_ALLOWED", "false")
        .env("SHOW_PASSWORD_HINT", "false")
        // Nothing leaves this PC: no fetching each saved site's icon from the internet (that
        // would tell the network which sites the vault has logins for).
        .env("DISABLE_ICON_DOWNLOAD", "true")
        .env("DOMAIN", format!("https://127.0.0.1:{}", c.port))
        .env("LOG_LEVEL", "warn")
        .stdin(Stdio::null())
        .stdout(
            log.as_ref()
                .and_then(|f| f.try_clone().ok())
                .map_or(Stdio::null(), Stdio::from),
        )
        .stderr(log.map_or(Stdio::null(), Stdio::from));
    // It goes when Rimba goes, even when Rimba is killed.
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        cmd.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
            Ok(())
        });
    }
    // No console window of its own.
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        &mut cmd,
        windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
    );
    match cmd.spawn() {
        Ok(ch) => {
            #[cfg(windows)]
            if !end_with_rimba(&ch) {
                // Never one that could outlive Rimba.
                eprintln!("[vault] the local server cannot be tied to Rimba: not started");
                let mut ch = ch;
                let _ = ch.kill();
                let _ = ch.wait();
                return;
            }
            SIGNUPS.store(signups, std::sync::atomic::Ordering::Relaxed);
            eprintln!(
                "[vault] local server started (pid {}, port {}, signups {})",
                ch.id(),
                c.port,
                if signups { "open" } else { "closed" }
            );
            *child = Some(ch);
        }
        Err(e) => eprintln!("[vault] cannot start the local server: {e}"),
    }
}

/// Whether the running server was started with signups open.
static SIGNUPS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Put the server in a job that Windows ends when Rimba's last handle to it goes, however Rimba
/// ends.
#[cfg(windows)]
fn end_with_rimba(child: &Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::System::JobObjects::*;
    // Never closed: its end is Rimba's.
    static JOB: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let job = *JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let set = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        );
        if set == 0 { 0 } else { job as usize }
    });
    job != 0 && unsafe { AssignProcessToJobObject(job as _, child.as_raw_handle() as _) } != 0
}

/// Stop the server (Storage is Cloud, or Rimba quits).
pub fn stop() {
    WATCHING.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Some(mut ch) = CHILD.lock().unwrap().take() {
        #[cfg(unix)]
        unsafe {
            libc::kill(ch.id() as i32, libc::SIGTERM);
        }
        #[cfg(unix)]
        for _ in 0..30 {
            if matches!(ch.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = ch.kill();
        let _ = ch.wait();
    }
}

/// The server's process is alive.
pub fn running() -> bool {
    CHILD
        .lock()
        .unwrap()
        .as_mut()
        .is_some_and(|ch| matches!(ch.try_wait(), Ok(None)))
}

/// After the first account exists, signups close: the server is started again without them.
pub fn close_signups_if_needed() {
    if running() && !signups_open() {
        if SIGNUPS.load(std::sync::atomic::Ordering::Relaxed) {
            eprintln!("[vault] signups close (an account exists, or the window ended)");
            stop();
            start_inner();
        }
    }
}

/// While signups are open, look every 20 s for the first account (or the window's end), then
/// close them.
pub fn watch_signups() {
    crate::bridge::post_ui_delayed(20_000, || {
        if !running() {
            WATCHING.store(false, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        close_signups_if_needed();
        if signups_open() {
            watch_signups();
        } else {
            WATCHING.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    });
}

/// Export backup: `<to>/rimba-vault-backup-YYYY-MM-DD[-n]/` with a consistent copy of the
/// database, the server's keys, the attachments and how to restore. Returns the folder.
pub fn export(to: &Path) -> Result<PathBuf, String> {
    let day = today();
    let mut target = to.join(format!("rimba-vault-backup-{day}"));
    let mut n = 2;
    while target.exists() {
        target = to.join(format!("rimba-vault-backup-{day}-{n}"));
        n += 1;
    }
    mkdir_private(&target)?;
    let data = dir().join("data");
    if !db_path().exists() {
        return Err("The local vault is empty: nothing to back up yet".into());
    }
    rimba_store::vault_db::copy(&db_path(), &target.join("db.sqlite3"))?;
    for entry in std::fs::read_dir(&data)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("rsa_key") {
            std::fs::copy(entry.path(), target.join(&name)).map_err(|e| e.to_string())?;
        }
    }
    for sub in ["attachments", "sends"] {
        if data.join(sub).is_dir() {
            copy_dir(&data.join(sub), &target.join(sub))?;
        }
    }
    let place = if cfg!(windows) {
        "%LOCALAPPDATA%\\Rimba\\vault\\data\\"
    } else {
        "~/.local/share/rimba/vault/data/"
    };
    let readme = format!(
        "Rimba Vault backup (Local).\n\nThe vault is encrypted with your master password: \
this copy is useless without it.\n\nTo restore: quit Rimba, delete db.sqlite3-wal and db.sqlite3-shm in \
{place} if they are there, then copy db.sqlite3, the rsa_key files, \
attachments/ and sends/ into that folder (replacing what is there), and start Rimba with \
Settings → Rimba Vault → Local.\n"
    );
    write_private(&target.join("README.txt"), readme.as_bytes())?;
    if let Some(mut c) = conf() {
        c.last_backup = now();
        let _ = save_conf(&c);
    }
    Ok(target)
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    mkdir_private(to)?;
    for e in std::fs::read_dir(from)
        .map_err(|e| e.to_string())?
        .flatten()
    {
        let p = e.path();
        if p.is_dir() {
            copy_dir(&p, &to.join(e.file_name()))?;
        } else {
            std::fs::copy(&p, to.join(e.file_name())).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// At start, with Local in use: when the vault has an account and no backup for 30 days, say so
/// once a day (Settings → Rimba Vault keeps saying it until there is one).
pub fn remind_backup() {
    if users() == 0 || backup_age_days().is_some_and(|d| d < 30) {
        return;
    }
    let Some(mut c) = conf() else { return };
    let day = now() / 86_400;
    if c.last_reminder == day {
        return;
    }
    c.last_reminder = day;
    let _ = save_conf(&c);
    let when = match backup_age_days() {
        None => "has never been backed up".to_string(),
        Some(d) => format!("was last backed up {d} days ago"),
    };
    // After the window is up, so the toast has somewhere to show.
    crate::bridge::post_ui_delayed(4000, move || {
        crate::toast::show(
            &format!("Your Rimba Vault {when}. Settings → Rimba Vault → Export backup"),
            None,
        );
    });
}

/// Days since the last backup (None: never).
pub fn backup_age_days() -> Option<u64> {
    conf()
        .map(|c| c.last_backup)
        .filter(|t| *t > 0)
        .map(|t| now().saturating_sub(t) / 86_400)
}

fn today() -> String {
    // Civil date from the epoch day (UTC), no time crate needed.
    let z = (now() / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }
}

// ------------------------------------------------------------------ Export backup (Settings)

use cef::*;

/// `vault.export`: ask for a folder (the system's folder picker), then write the backup there.
pub fn export_ask() {
    let host = crate::panel::browser(crate::panel::Kind::Settings)
        .or_else(|| crate::views::with_ui(|ui| ui.settings_view.as_ref().and_then(|v| v.browser())))
        .and_then(|b| b.host());
    let Some(host) = host else { return };
    let home = crate::app::home_dir()
        .map(|h| h.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut cb = ExportFolder::new();
    host.run_file_dialog(
        FileDialogMode::OPEN_FOLDER,
        Some(&CefString::from("Save the Rimba Vault backup in")),
        Some(&CefString::from(home.as_str())),
        None,
        Some(&mut cb),
    );
}

fn first_path(list: &mut CefStringList) -> Option<String> {
    let raw: *mut cef::sys::_cef_string_list_t = list.into();
    unsafe {
        if cef::sys::cef_string_list_size(raw) == 0 {
            return None;
        }
        let mut value: cef::sys::cef_string_t = std::mem::zeroed();
        if cef::sys::cef_string_list_value(raw, 0, &mut value) == 0 {
            return None;
        }
        Some(CefString::from(&value as *const cef::sys::cef_string_t).to_string())
    }
}

wrap_run_file_dialog_callback! {
    struct ExportFolder;

    impl RunFileDialogCallback {
        fn on_file_dialog_dismissed(&self, file_paths: Option<&mut CefStringList>) {
            let Some(folder) = file_paths.and_then(first_path) else { return };
            match export(Path::new(&folder)) {
                Ok(p) => {
                    eprintln!("[vault] backup written to {}", p.display());
                    crate::toast::show(&format!("Backup saved in {}", p.display()), None);
                }
                Err(e) => {
                    eprintln!("[vault] backup failed: {e}");
                    crate::toast::show(&format!("Backup failed: {e}"), None);
                }
            }
            crate::settingsview::emit_state();
        }
    }
}

/// `vault.export_to`: the checks write a backup to a given folder (no dialog). Only folders under
/// the system temp directory are accepted, so a page cannot aim it elsewhere.
pub fn export_to(folder: &str) {
    let p = Path::new(folder);
    let tmp = std::env::temp_dir();
    if !p.starts_with(&tmp) || folder.contains("..") {
        return eprintln!("[vault] refused a backup folder outside {}", tmp.display());
    }
    match export(p) {
        Ok(t) => eprintln!("[vault] backup written to {}", t.display()),
        Err(e) => eprintln!("[vault] backup failed: {e}"),
    }
    crate::settingsview::emit_state();
}
