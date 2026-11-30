#!/usr/bin/env bash
# Rimba's XDG portal code (file_chooser.rs) against fakeportal.py on a private bus: the
# `portal_round_trip` test, then what each call asked for. Never reaches the desktop's portal.
# Run inside the rimba-dev toolbox from the repository root.
set -u
here="$(cd "$(dirname "$0")" && pwd)"; root="$(cd "$here/../.." && pwd)"
tmp="$(mktemp -d "$root/target/e2e-tmp/portal-XXXXXX")"
answer="$tmp/My Page.mhtml"
python3 -I "$here/fakeportal.py" "$tmp/bus" "$answer" "$tmp/calls.jsonl" > "$tmp/out" 2>/dev/null & fp=$!
for _ in $(seq 100); do grep -q ready "$tmp/out" 2>/dev/null && break; sleep 0.05; done
RIMBA_TEST_PORTAL_BUS="unix:path=$tmp/bus" RIMBA_TEST_PORTAL_ANSWER="$answer" CEF_PATH="$root/third_party/cef" \
  cargo test -q -p rimba portal_round_trip -- --ignored 2>&1 | grep -E "test result|panicked|assert|portal_round_trip"
rc=${PIPESTATUS[0]}
echo "--- what Rimba asked the portal:"; cat "$tmp/calls.jsonl"
kill "$fp" 2>/dev/null; wait "$fp" 2>/dev/null
find "$tmp" -depth -delete
exit "$rc"
