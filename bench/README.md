# Benchmark

`RIMBA_FILTERS=<folder with easylist.txt, easyprivacy.txt> cargo run --release -p rimba-bench -- --reps 3 --settle 60 --sample 30 --out bench/results/<date>`
(inside the toolbox, after `just build release`; Chrome and Firefox are unpacked under
`bench/work/`, which git ignores).

For each browser and repetition the harness starts a private Xvfb (never your screen), launches
the browser with a fresh profile and the ten sites in `sites.txt`, waits `settle` seconds, then
samples for `sample` seconds.

- Memory: sum of PSS over the browser's whole process tree, averaged over the samples. PSS splits
  shared pages between the processes that share them, so browsers are comparable.
- CPU: user plus system time of the tree over the sample window, as a percentage of one core.
- Load time: `loadEventEnd` of each page from the DevTools protocol (Chromium family only).
- First window: time from launch to a mapped window of at least 500 px.

Since phase 2 Rimba has real tabs, each tab its own frameless Chrome-style window. For the
benchmark, `--bench-sites` opens every site after the first as a background tab (a hidden tab
window), so `rimba` and `rimba-noblock` are ten tabs in one browser, like `chrome`. The phase-1
rows (ten separate plain windows) are kept in `results/2026-11-24.*` for comparison.
`rimba-noblock` is Rimba with an empty ad-block engine (Chrome and Firefox block nothing).

`RIMBA_FILTERS` is required for the `rimba` configuration (ad blocking on). Fetch the lists with
`tools/fetch-filterlists.sh` (they land in `~/.local/share/rimba/filters`) and point the variable at
that folder; the harness links it into Rimba's private data directory. Without it the harness exits
with an error before starting anything, and after startup it checks that Rimba's log shows a list
loaded, so a run with blocking silently off cannot be recorded as "on": it stops that run, cleans
up its browser and display, keeps the runs already written to the results file, and exits 3.

`chrome-windows` is Chrome with each of the ten sites in its own window (the phase-1 comparison, kept for reference). `chrome` is the usual ten tabs in one window; compare Rimba with that. Run with `--only rimba,rimba-noblock,chrome`.

Since phase 7: the JSON has the mean PSS and process count by process type (`by_type`: browser,
renderer, gpu-or-utility, ...). Rimba's zygote forks keep the name `--type=zygote`, so a fork is
told by its parent (see `kind_of`). Extra Rimba rows: `rimba-sleep` (`RIMBA_SLEEP_SECS` set to
`--sleep-secs`, default 20, shorter than `--settle`, so the sample is "inactive tabs already asleep";
`tabs_slept` counts them from the log), and the experiments `rimba-psite` (`--process-per-site`) and
`rimba-limit6` (`--renderer-process-limit=6`; not shipped, it puts pages of different sites in one
process). `--cold-start N` starts Rimba N times on a fresh profile with a local page and prints the
time to the first mapped window and the first contentful paint (`RIMBA_FILTERS` is linked in when set).
Set `TMPDIR` to a folder on the home disk (`target/e2e-tmp/...`): each run's profile is 100-150 MB.
