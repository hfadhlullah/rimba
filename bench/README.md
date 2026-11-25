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

Rimba has one page in phase 1. For the benchmark, `--bench-sites` opens every site after the
first in its own plain window, one Chrome-style browser each, standing in for tabs.
`rimba-noblock` is Rimba with an empty ad-block engine (Chrome and Firefox block nothing).

`RIMBA_FILTERS` is required for the `rimba` configuration (ad blocking on). Fetch the lists with
`tools/fetch-filterlists.sh` (they land in `~/.local/share/rimba/filters`) and point the variable at
that folder; the harness links it into Rimba's private data directory. Without it the harness exits
with an error before starting anything, and after startup it checks that Rimba's log shows a list
loaded, so a run with blocking silently off cannot be recorded as "on": it stops that run, cleans
up its browser and display, keeps the runs already written to the results file, and exits 3.

`chrome-windows` is Chrome with each of the ten sites in its own window, the same arrangement as
Rimba's ten windows. `chrome` is the usual ten tabs in one window. Both run by default; compare Rimba with both.
