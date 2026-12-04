//! Memory, CPU and load-time benchmark: Rimba vs Chrome vs Firefox.
//!
//! For each browser and repetition: start a private Xvfb, launch the browser with a fresh
//! profile and the sites in `bench/sites.txt`, wait `--settle` seconds, then sample for
//! `--sample` seconds. Memory is the sum of PSS over the browser's whole process tree (PSS
//! splits shared pages between the processes sharing them, so the total is comparable
//! across browsers). CPU is user+system time of the tree over the sample window.
//! Load times come from the page's navigation timing over the DevTools protocol, so they
//! exist for Chromium-based browsers only. Results go to `bench/results/<name>.json`.
//!
//! `brave` is Brave (Shields on, its default) with ten tabs, launched like `chrome`.
//! `chrome-windows` is Chrome with each site in its own window (the same arrangement as
//! Rimba's ten windows); `chrome` is the usual ten tabs in one window.
//! The `rimba` configuration needs ad-block filter lists: set `RIMBA_FILTERS` to a folder
//! holding `easylist.txt` and so on (`tools/fetch-filterlists.sh`). The harness refuses to
//! run it without, and stops (exit 3, keeping the runs already written) if Rimba's log
//! shows no list loaded.
//!
//! Other Rimba rows: `rimba-sleep` (inactive tabs sleep after `--sleep-secs`, shorter than
//! `--settle`, so the sample is "tabs already asleep"), `rimba-psite` (`--process-per-site`) and
//! `rimba-limit6` (`--renderer-process-limit=6`), the last two experiments only. `rimba-novault`
//! (Rimba Vault off, as Chrome and Brave have no password manager), `rimba-nospare` (no warm spare
//! renderer) and `rimba-pps10` (same-site pages share a renderer up to 10 main frames) are
//! experiments too; `COLD_NOVAULT=1` runs `--cold-start` with Rimba Vault off.
//! The JSON also holds the mean PSS and process count by process type (`by_type`).
//! `--cold-start N` instead starts Rimba N times on a fresh profile with a local page and prints
//! the time to the first mapped window and to the first contentful paint.
//!
//! Usage: rimba-bench [--only rimba,rimba-noblock,chrome,chrome-windows,firefox,brave] [--reps 3] [--settle 60]
//!        [--sample 30] [--out bench/results/run] [--rimba target/bundle] [--chrome PATH]
//!        [--firefox PATH] [--brave PATH] [--sites bench/sites.txt] [--sleep-secs 20] [--cold-start N]

use serde_json::{Value, json};
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

struct Opts {
    only: Vec<String>,
    reps: usize,
    settle: u64,
    sample: u64,
    out: PathBuf,
    rimba: PathBuf,
    chrome: PathBuf,
    firefox: PathBuf,
    brave: PathBuf,
    sites: PathBuf,
    sleep_secs: u64,
    cold_start: usize,
    /// `--bfcache`: after the sample, check Back on every page (`bfcache_check`).
    bfcache: bool,
}

fn parse() -> Opts {
    let mut o = Opts {
        only: vec![
            "rimba".into(),
            "rimba-noblock".into(),
            "chrome".into(),
            "chrome-windows".into(),
            "firefox".into(),
        ],
        reps: 3,
        settle: 60,
        sample: 30,
        out: PathBuf::from("bench/results/run"),
        rimba: PathBuf::from("target/bundle"),
        chrome: PathBuf::from("bench/work/chrome/opt/google/chrome/chrome"),
        firefox: PathBuf::from("bench/work/firefox/firefox"),
        brave: PathBuf::from("bench/work/brave/brave"),
        sites: PathBuf::from("bench/sites.txt"),
        sleep_secs: 20,
        cold_start: 0,
        bfcache: false,
    };
    let mut args = std::env::args().skip(1);
    let abs = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    while let Some(a) = args.next() {
        let mut next = || args.next().expect("missing value");
        match a.as_str() {
            "--only" => o.only = next().split(',').map(String::from).collect(),
            "--reps" => o.reps = next().parse().unwrap(),
            "--settle" => o.settle = next().parse().unwrap(),
            "--sample" => o.sample = next().parse().unwrap(),
            "--out" => o.out = next().into(),
            "--rimba" => o.rimba = next().into(),
            "--chrome" => o.chrome = next().into(),
            "--firefox" => o.firefox = next().into(),
            "--brave" => o.brave = next().into(),
            "--sites" => o.sites = next().into(),
            "--sleep-secs" => o.sleep_secs = next().parse().unwrap(),
            "--cold-start" => o.cold_start = next().parse().unwrap(),
            "--bfcache" => o.bfcache = true,
            other => panic!("unknown option {other}"),
        }
    }
    o.rimba = abs(&o.rimba);
    o.chrome = abs(&o.chrome);
    o.firefox = abs(&o.firefox);
    o.brave = abs(&o.brave);
    o
}

// ---------------------------------------------------------------- /proc

fn children_map() -> HashMap<u32, Vec<u32>> {
    let mut map: HashMap<u32, Vec<u32>> = HashMap::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else {
                continue;
            };
            if let Some(ppid) = ppid_of(pid) {
                map.entry(ppid).or_default().push(pid);
            }
        }
    }
    map
}

fn ppid_of(pid: u32) -> Option<u32> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = stat.rsplit_once(')')?.1;
    after.split_whitespace().nth(1)?.parse().ok()
}

fn tree(root: u32) -> Vec<u32> {
    let map = children_map();
    let mut out = vec![root];
    let mut i = 0;
    while i < out.len() {
        if let Some(kids) = map.get(&out[i]) {
            out.extend(kids);
        }
        i += 1;
    }
    out
}

/// PSS in KiB summed over the tree.
fn pss_kib(pids: &[u32]) -> u64 {
    pids.iter()
        .filter_map(|p| fs::read_to_string(format!("/proc/{p}/smaps_rollup")).ok())
        .filter_map(|t| {
            t.lines()
                .find(|l| l.starts_with("Pss:"))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
        })
        .sum()
}

/// The process type of `pid`, from its command line. CEF's zygote forks keep the name
/// `--type=zygote`, so a fork is told by its parent: a child of the sandboxed zygote is a
/// renderer, a child of the unsandboxed one is the GPU or a utility process.
fn kind_of(pid: u32, ppid: u32) -> String {
    let cmd = |p: u32| fs::read(format!("/proc/{p}/cmdline")).unwrap_or_default();
    let text = String::from_utf8_lossy(&cmd(pid)).replace('\0', " ");
    let ty = |t: &str| {
        t.split_whitespace()
            .find_map(|w| w.strip_prefix("--type=").map(String::from))
    };
    match ty(&text) {
        None => "browser".into(),
        Some(t) if t == "zygote" => {
            let parent = String::from_utf8_lossy(&cmd(ppid)).replace('\0', " ");
            if ty(&parent).as_deref() != Some("zygote") {
                "zygote".into()
            } else if parent.contains("--no-zygote-sandbox") {
                "gpu-or-utility".into()
            } else {
                "renderer".into()
            }
        }
        Some(t) => t,
    }
}

/// PSS in KiB and count by process type over the tree.
fn breakdown(pids: &[u32]) -> HashMap<String, (u64, usize)> {
    let mut out: HashMap<String, (u64, usize)> = HashMap::new();
    for &p in pids {
        let Some(ppid) = ppid_of(p) else { continue };
        let kib = pss_kib(&[p]);
        let e = out.entry(kind_of(p, ppid)).or_default();
        e.0 += kib;
        e.1 += 1;
    }
    out
}

/// user + system clock ticks of the tree.
fn cpu_ticks(pids: &[u32]) -> u64 {
    pids.iter()
        .filter_map(|p| {
            let stat = fs::read_to_string(format!("/proc/{p}/stat")).ok()?;
            let f: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
            Some(f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?)
        })
        .sum()
}

// ---------------------------------------------------------------- DevTools

fn http_get(port: u16, path: &str) -> Option<String> {
    let mut s = match TcpStream::connect(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[bench] connect {port}: {e}");
            return None;
        }
    };
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut raw = Vec::new();
    let _ = s.read_to_end(&mut raw); // a read timeout after the body still leaves the bytes
    let text = String::from_utf8_lossy(&raw).into_owned();
    match text.split_once("\r\n\r\n") {
        Some((_, body)) => Some(body.to_string()),
        None => {
            eprintln!("[bench] odd reply from {port}: {} bytes", raw.len());
            None
        }
    }
}

/// Navigation timing (ms to load event) for every page target.
fn load_times(port: u16) -> Vec<Value> {
    let Some(list) = http_get(port, "/json").and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        eprintln!("[bench] no DevTools answer on port {port}");
        return vec![];
    };
    let mut out = vec![];
    for t in list.as_array().cloned().unwrap_or_default() {
        let url = t["url"].as_str().unwrap_or("");
        if t["type"] != "page" || !url.starts_with("http") {
            continue;
        }
        let Some(ws) = t["webSocketDebuggerUrl"].as_str() else {
            continue;
        };
        let (mut sock, _) = match tungstenite::connect(ws) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[bench] cannot open {ws}: {e}");
                continue;
            }
        };
        // Requests the page made (blocked ones never start, so are not counted) and the bytes
        // the browser reports for them (transferSize; 0 for cross-origin resources without
        // Timing-Allow-Origin, so a lower bound).
        let expr = "(()=>{const n=performance.getEntriesByType('navigation')[0]; const rs=performance.getEntriesByType('resource'); return n?{load:Math.round(n.loadEventEnd),dcl:Math.round(n.domContentLoadedEventEnd),fcp:Math.round((performance.getEntriesByName('first-contentful-paint')[0]||{}).startTime||0),requests:rs.length+1,bytes:rs.reduce((a,x)=>a+(x.transferSize||0),n.transferSize||0)}:null})()";
        let msg = json!({"id":1,"method":"Runtime.evaluate","params":{"expression":expr,"returnByValue":true}});
        if sock
            .send(tungstenite::Message::Text(msg.to_string()))
            .is_err()
        {
            continue;
        }
        if let Ok(tungstenite::Message::Text(reply)) = sock.read() {
            let v: Value = serde_json::from_str(&reply).unwrap_or_default();
            out.push(json!({"url": url, "timing": v["result"]["result"]["value"]}));
        }
        let _ = sock.close(None);
    }
    out
}

/// Evaluate `expr` in a page over an open DevTools socket; the value, or Null.
fn eval(
    sock: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>,
    id: u64,
    expr: &str,
) -> Value {
    let msg = json!({"id":id,"method":"Runtime.evaluate","params":{"expression":expr,"returnByValue":true,"awaitPromise":true}});
    if sock
        .send(tungstenite::Message::Text(msg.to_string()))
        .is_err()
    {
        return Value::Null;
    }
    for _ in 0..50 {
        match sock.read() {
            Ok(tungstenite::Message::Text(reply)) => {
                let v: Value = serde_json::from_str(&reply).unwrap_or_default();
                if v["id"] == id {
                    return v["result"]["result"]["value"].clone();
                }
            }
            _ => return Value::Null,
        }
    }
    Value::Null
}

/// `--bfcache`: for every page, mark the window, follow its first same-site link, go Back, and
/// see whether the marked window came back (restored from the back-forward cache) or the page
/// loaded again. One entry per page: url, the link followed, and `restored`.
fn bfcache_check(port: u16) -> Vec<Value> {
    let Some(list) = http_get(port, "/json").and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return vec![];
    };
    let mut out = vec![];
    for t in list.as_array().cloned().unwrap_or_default() {
        let url = t["url"].as_str().unwrap_or("").to_string();
        if t["type"] != "page" || !url.starts_with("http") {
            continue;
        }
        let Some(ws) = t["webSocketDebuggerUrl"].as_str() else {
            continue;
        };
        let Ok((mut sock, _)) = tungstenite::connect(ws) else {
            continue;
        };
        if let tungstenite::stream::MaybeTlsStream::Plain(s) = sock.get_ref() {
            let _ = s.set_read_timeout(Some(Duration::from_secs(20)));
        }
        let link = eval(
            &mut sock,
            1,
            "(()=>{window.__rimbaBf=1;const h=location.href.split('#')[0];const a=[...document.querySelectorAll('a[href]')].map(a=>a.href).find(u=>{try{const x=new URL(u);return x.origin===location.origin&&u.split('#')[0]!==h&&/^https?:/.test(u)}catch(e){return false}});return a||null})()",
        );
        let Some(link) = link.as_str().map(str::to_string) else {
            out.push(json!({"url": url, "link": null, "restored": null}));
            let _ = sock.close(None);
            continue;
        };
        eval(
            &mut sock,
            2,
            &format!("location.href={}", Value::String(link.clone())),
        );
        sleep(Duration::from_secs(6));
        eval(&mut sock, 3, "history.back()");
        sleep(Duration::from_secs(3));
        let restored = eval(&mut sock, 4, "window.__rimbaBf===1");
        out.push(json!({"url": url, "link": link, "restored": restored}));
        let _ = sock.close(None);
    }
    out
}

// ---------------------------------------------------------------- launching

struct Run {
    xvfb: Child,
    browser: Child,
    display: String,
    profile: PathBuf,
}

impl Drop for Run {
    fn drop(&mut self) {
        let pids = tree(self.browser.id());
        for p in pids.iter().rev() {
            let _ = Command::new("kill").args(["-9", &p.to_string()]).status();
        }
        let _ = self.browser.wait();
        let _ = self.xvfb.kill();
        let _ = self.xvfb.wait();
        if std::env::var_os("COLD_PROFILE").map(PathBuf::from).as_ref() != Some(&self.profile) {
            let _ = fs::remove_dir_all(&self.profile);
        }
    }
}

fn sites(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .expect("sites file")
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

fn start_xvfb(display: &str) -> Child {
    // A killed Xvfb leaves its lock and socket behind, and the next one refuses to start.
    let num = display.trim_start_matches(':');
    let _ = fs::remove_file(format!("/tmp/.X{num}-lock"));
    let _ = fs::remove_file(format!("/tmp/.X11-unix/X{num}"));
    let c = Command::new("Xvfb")
        .args([display, "-screen", "0", "1440x900x24", "+extension", "GLX"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("Xvfb");
    sleep(Duration::from_millis(800));
    c
}

/// Wait for the first top-level window to be mapped on the display. Returns ms since `t0`.
fn wait_window(display: &str, t0: Instant) -> Option<u128> {
    while t0.elapsed() < Duration::from_secs(30) {
        // A mapped window of at least 500 px width (xwininfo prints WxH+X+Y per window).
        let out = Command::new("xwininfo")
            .env("DISPLAY", display)
            .args(["-root", "-tree"])
            .output()
            .ok()?;
        let big = String::from_utf8_lossy(&out.stdout).lines().any(|l| {
            l.split_whitespace()
                .filter(|w| !w.starts_with("0x") && w.contains('+'))
                .find_map(|w| {
                    w.split_once('x').and_then(|(a, b)| {
                        Some((
                            a.parse::<u32>().ok()?,
                            b.split('+').next()?.parse::<u32>().ok()?,
                        ))
                    })
                })
                .is_some_and(|(w, h)| w >= 500 && h >= 300)
        });
        if big {
            return Some(t0.elapsed().as_millis());
        }
        sleep(Duration::from_millis(20));
    }
    None
}

/// The blocking configuration without filter lists would silently measure "blocker empty".
fn require_filters() {
    let dir = std::env::var_os("RIMBA_FILTERS").map(PathBuf::from);
    let has_lists = dir.as_ref().is_some_and(|d| {
        fs::read_dir(d).is_ok_and(|rd| {
            rd.flatten()
                .any(|e| e.path().extension().is_some_and(|x| x == "txt"))
        })
    });
    if !has_lists {
        eprintln!(
            "[bench] the `rimba` configuration (ad blocking on) needs RIMBA_FILTERS=<folder with the filter lists>; got {dir:?}. Run tools/fetch-filterlists.sh and set it, or leave `rimba` out of --only."
        );
        std::process::exit(2);
    }
}

/// After startup: the Rimba log must show a filter list loaded, else the run is invalid.
fn filters_loaded(kind: &str) -> bool {
    let log = fs::read_to_string(std::env::temp_dir().join(format!("rimba-bench-{kind}.log")))
        .unwrap_or_default();
    let ok = log.contains("[adblock] loaded ");
    if !ok {
        eprintln!(
            "[bench] {kind}: Rimba's log shows no filter list loaded, so blocking was off; stopping (results so far are kept)."
        );
    }
    ok
}

fn launch(kind: &str, o: &Opts, n: usize, port: u16) -> (Run, Instant) {
    let display = format!(":{}", 90 + n % 5);
    let xvfb = start_xvfb(&display);
    let profile = std::env::temp_dir().join(format!("rimba-bench-{kind}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&profile);
    fs::create_dir_all(&profile).unwrap();
    let urls = sites(&o.sites);
    let t0 = Instant::now();
    let browser = match kind {
        k if k.starts_with("rimba") => {
            // Private data dir; keep the downloaded filter lists via a symlink.
            let rimba_dir = profile.join("rimba");
            fs::create_dir_all(&rimba_dir).unwrap();
            if let Some(src) = std::env::var_os("RIMBA_FILTERS") {
                let _ = std::os::unix::fs::symlink(src, rimba_dir.join("filters"));
            }
            // Rimba Vault (Bitwarden) off, as Settings → Extensions writes it: Chrome and Brave
            // run with no password manager.
            if kind.contains("novault") {
                fs::write(rimba_dir.join("extensions-off"), "rimba-vault\n").unwrap();
            }
            let mut c = Command::new(o.rimba.join("rimba"));
            c.current_dir(&o.rimba)
                .env("DISPLAY", &display)
                .env("XDG_DATA_HOME", &profile)
                .args(["--ozone-platform=x11", "--disable-gpu"])
                .arg(format!("--remote-debugging-port={port}"))
                .arg(format!("--bench-sites={}", o.sites.canonicalize().unwrap().display()))
                .arg(&urls[0]);
            match kind {
                "rimba-noblock" => {
                    c.env("RIMBA_NO_ADBLOCK", "1");
                }
                "rimba-sleep" => {
                    c.env("RIMBA_SLEEP_SECS", o.sleep_secs.to_string());
                }
                "rimba-psite" => {
                    c.arg("--process-per-site");
                }
                "rimba-limit6" => {
                    c.arg("--renderer-process-limit=6");
                }
                // Experiments (explore run 2026-12-03-lighter-faster): no warm spare renderer;
                // same-site pages share a renderer up to 10 main frames (sites stay apart).
                "rimba-nospare" => {
                    c.arg("--disable-features=SpareRendererForSitePerProcess");
                }
                "rimba-pps10" => {
                    c.arg("--enable-features=ProcessPerSiteUpToMainFrameThreshold:ProcessPerSiteMainFrameThreshold/10");
                }
                _ => {}
            }
            c
        }
        "chrome" | "chrome-windows" | "brave" => {
            // Brave: its own build (Shields, its ad and tracker blocking, on by default), run
            // exactly like Chrome's ten tabs.
            let mut c = Command::new(if kind == "brave" { &o.brave } else { &o.chrome });
            c.env("DISPLAY", &display)
                .arg(format!("--user-data-dir={}", profile.display()))
                .args(["--no-first-run", "--no-default-browser-check", "--no-sandbox", "--disable-gpu", "--ozone-platform=x11", "--password-store=basic", "--use-mock-keychain"])
                .arg(format!("--remote-debugging-port={port}"));
            if kind == "chrome-windows" {
                c.arg("--new-window").arg(&urls[0]);
            } else {
                c.args(&urls);
            }
            c
        }
        "firefox" => {
            fs::write(
                profile.join("user.js"),
                "user_pref(\"browser.shell.checkDefaultBrowser\", false);\nuser_pref(\"browser.startup.homepage_override.mstone\", \"ignore\");\nuser_pref(\"startup.homepage_welcome_url\", \"\");\nuser_pref(\"datareporting.policy.dataSubmissionEnabled\", false);\nuser_pref(\"browser.aboutwelcome.enabled\", false);\nuser_pref(\"gfx.webrender.software\", true);\nuser_pref(\"layers.acceleration.disabled\", true);\n",
            )
            .unwrap();
            let mut c = Command::new(&o.firefox);
            c.env("DISPLAY", &display)
                .env("MOZ_ENABLE_WAYLAND", "0")
                .env("MOZ_WEBRENDER", "1")
                .args(["--no-remote", "--new-instance", "--profile"])
                .arg(&profile)
                .args(&urls);
            c
        }
        other => panic!("unknown browser {other}"),
    }
    // The toolbox sees the desktop's Wayland socket: keep every browser on its private X display.
    .env_remove("WAYLAND_DISPLAY")
    .stdout(Stdio::null())
    .stderr(match fs::File::create(std::env::temp_dir().join(format!("rimba-bench-{kind}.log"))) {
        Ok(f) => Stdio::from(f),
        Err(_) => Stdio::null(),
    })
    .spawn()
    .unwrap_or_else(|e| panic!("cannot start {kind}: {e}"));
    (
        Run {
            xvfb,
            browser,
            display,
            profile,
        },
        t0,
    )
}

/// Chrome with the sites after the first in their own windows: a second `chrome` command on
/// the same profile hands `--new-window <url>` to the running instance and exits.
fn open_chrome_windows(o: &Opts, run: &Run) {
    sleep(Duration::from_secs(4));
    for url in sites(&o.sites).iter().skip(1) {
        let _ = Command::new(&o.chrome)
            .env("DISPLAY", &run.display)
            .env_remove("WAYLAND_DISPLAY")
            .arg(format!("--user-data-dir={}", run.profile.display()))
            .args(["--no-sandbox", "--new-window", url])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        sleep(Duration::from_millis(500));
    }
}

fn main() {
    let o = parse();
    if o.cold_start > 0 {
        return cold_start(&o);
    }
    if o.only
        .iter()
        .any(|k| k.starts_with("rimba") && k != "rimba-noblock")
    {
        require_filters(); // before any Xvfb or browser starts
    }
    fs::create_dir_all(o.out.parent().unwrap_or(Path::new("."))).ok();
    let hz = 100.0; // clock ticks per second on Linux
    let mut results = vec![];
    let mut n = 0;
    let mut invalid = false;
    'all: for kind in &o.only {
        for rep in 1..=o.reps {
            n += 1;
            let port = 9400 + n as u16;
            eprintln!("[bench] {kind} run {rep}/{}: start", o.reps);
            let (run, t0) = launch(kind, &o, n, port);
            let first_window_ms = wait_window(&run.display, t0);
            let root = run.browser.id();
            if kind == "chrome-windows" {
                open_chrome_windows(&o, &run);
            }
            sleep(Duration::from_secs(o.settle));
            if kind.starts_with("rimba") && kind != "rimba-noblock" && !filters_loaded(kind) {
                drop(run); // stops the browser and Xvfb, removes the profile
                invalid = true;
                break 'all;
            }
            let pids0 = tree(root);
            let (ticks0, t_start) = (cpu_ticks(&pids0), Instant::now());
            let mut pss_samples = vec![];
            let mut procs = 0;
            let mut by_type: HashMap<String, (u64, usize, usize)> = HashMap::new();
            while t_start.elapsed() < Duration::from_secs(o.sample) {
                let pids = tree(root);
                procs = procs.max(pids.len());
                pss_samples.push(pss_kib(&pids));
                for (k, (kib, n)) in breakdown(&pids) {
                    let e = by_type.entry(k).or_default();
                    e.0 += kib;
                    e.1 += n;
                    e.2 += 1;
                }
                sleep(Duration::from_secs(3));
            }
            let slept =
                fs::read_to_string(std::env::temp_dir().join(format!("rimba-bench-{kind}.log")))
                    .map(|l| l.matches(": sleeping").count())
                    .unwrap_or(0);
            let by_type: Value = by_type
                .into_iter()
                .map(|(k, (kib, n, samples))| {
                    let m = samples.max(1) as f64;
                    (
                        k,
                        json!({"pss_mib_mean": (kib as f64 / m / 1024.0 * 10.0).round() / 10.0, "processes_mean": (n as f64 / m * 10.0).round() / 10.0}),
                    )
                })
                .collect::<serde_json::Map<_, _>>()
                .into();
            let pids1 = tree(root);
            let ticks1 = cpu_ticks(&pids1);
            let cpu_pct =
                (ticks1.saturating_sub(ticks0)) as f64 / hz / t_start.elapsed().as_secs_f64()
                    * 100.0;
            let pss_mean =
                pss_samples.iter().sum::<u64>() as f64 / pss_samples.len().max(1) as f64 / 1024.0;
            let loads = if kind != "firefox" {
                load_times(port)
            } else {
                vec![]
            };
            eprintln!(
                "[bench] {kind} run {rep}: first window {first_window_ms:?} ms, PSS {pss_mean:.0} MiB, CPU {cpu_pct:.1}%, {procs} processes, {} pages timed",
                loads.len()
            );
            results.push(json!({
                "browser": kind, "rep": rep,
                "first_window_ms": first_window_ms,
                "pss_mib_mean": (pss_mean * 10.0).round() / 10.0,
                "pss_mib_samples": pss_samples.iter().map(|k| k / 1024).collect::<Vec<_>>(),
                "cpu_percent_of_one_core": (cpu_pct * 10.0).round() / 10.0,
                "processes_max": procs,
                "by_type": by_type,
                "tabs_slept": slept,
                "load_times": loads,
                "bfcache": if o.bfcache && kind != "firefox" { Value::Array(bfcache_check(port)) } else { Value::Null },
            }));
            drop(run);
            fs::write(
                o.out.with_extension("json"),
                serde_json::to_string_pretty(
                    &json!({"settle_s": o.settle, "sample_s": o.sample, "runs": results}),
                )
                .unwrap(),
            )
            .unwrap();
        }
    }
    if invalid {
        // Completed runs are already in the results file; the invalid one is not.
        std::process::exit(3);
    }
}

/// `--cold-start N`: Rimba started N times on a fresh profile with a local page; the time from
/// the process start to the first mapped window and to the page's first contentful paint.
fn cold_start(o: &Opts) {
    let mut rows = vec![];
    for i in 1..=o.cold_start {
        let display = format!(":{}", 90 + i % 5);
        let xvfb = start_xvfb(&display);
        // COLD_PROFILE=<dir>: the same profile every time, kept (a start after the first, as a user
        // has it: Bitwarden installed, its first-run page already shown). Run once to warm it up.
        let kept = std::env::var_os("COLD_PROFILE").map(PathBuf::from);
        let profile = kept.clone().unwrap_or_else(|| {
            std::env::temp_dir().join(format!("rimba-bench-cold-{}", std::process::id()))
        });
        if kept.is_none() {
            let _ = fs::remove_dir_all(&profile);
        }
        fs::create_dir_all(&profile).unwrap();
        // With the filter lists in place, as in daily use (parsing them is part of the start).
        if let Some(src) = std::env::var_os("RIMBA_FILTERS") {
            let dir = profile.join("rimba");
            fs::create_dir_all(&dir).unwrap();
            let _ = std::os::unix::fs::symlink(src, dir.join("filters"));
        }
        if std::env::var_os("COLD_NOVAULT").is_some() {
            let dir = profile.join("rimba");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("extensions-off"), "rimba-vault\n").unwrap();
        }
        let port = 9500 + i as u16;
        let epoch0 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs_f64()
            * 1000.0;
        let t0 = Instant::now();
        let browser = Command::new(o.rimba.join("rimba"))
            .current_dir(&o.rimba)
            .env("DISPLAY", &display)
            .env("XDG_DATA_HOME", &profile)
            .env_remove("WAYLAND_DISPLAY")
            .args(["--ozone-platform=x11"])
            .arg(format!("--remote-debugging-port={port}"))
            .arg("data:text/html,<title>cold</title><h1>cold start</h1>")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("rimba");
        let mut run = Run {
            xvfb,
            browser,
            display: display.clone(),
            profile,
        };
        let window = wait_window(&display, t0);
        let mut fcp = None;
        while t0.elapsed() < Duration::from_secs(20) && fcp.is_none() {
            if let Some(list) =
                http_get(port, "/json").and_then(|t| serde_json::from_str::<Value>(&t).ok())
            {
                for t in list.as_array().cloned().unwrap_or_default() {
                    if t["type"] != "page" || !t["url"].as_str().unwrap_or("").starts_with("data:")
                    {
                        continue;
                    }
                    let Some(ws) = t["webSocketDebuggerUrl"].as_str() else {
                        continue;
                    };
                    let Ok((mut sock, _)) = tungstenite::connect(ws) else {
                        continue;
                    };
                    let expr = "(()=>{const f=performance.getEntriesByName('first-contentful-paint')[0];return f?performance.timeOrigin+f.startTime:0})()";
                    let msg = json!({"id":1,"method":"Runtime.evaluate","params":{"expression":expr,"returnByValue":true}});
                    if sock
                        .send(tungstenite::Message::Text(msg.to_string()))
                        .is_ok()
                        && let Ok(tungstenite::Message::Text(r)) = sock.read()
                    {
                        let v: Value = serde_json::from_str(&r).unwrap_or_default();
                        let abs = v["result"]["result"]["value"].as_f64().unwrap_or(0.0);
                        if abs > 0.0 {
                            fcp = Some((abs - epoch0).round());
                        }
                    }
                    let _ = sock.close(None);
                }
            }
            sleep(Duration::from_millis(100));
        }
        eprintln!(
            "[bench] cold start {i}/{}: first window {window:?} ms, first paint {fcp:?} ms",
            o.cold_start
        );
        rows.push(json!({"run": i, "first_window_ms": window, "first_paint_ms": fcp}));
        // Drop kills the whole tree, removes the profile and stops Xvfb.
        let _ = &mut run;
        drop(run);
    }
    fs::write(
        o.out.with_extension("json"),
        serde_json::to_string_pretty(&json!({"cold_start": rows})).unwrap(),
    )
    .unwrap();
}
