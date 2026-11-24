# Benchmark

`cargo run --release -p rimba-bench -- --reps 3 --settle 60 --sample 30 --out bench/results/<date>`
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
