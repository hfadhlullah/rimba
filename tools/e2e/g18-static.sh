#!/usr/bin/env bash
# G-18: the two token files are identical, the built interface has no remote URLs.
# (The overlays' own requests are checked in g18-overlays.mjs.)
cd "$(dirname "$0")/../.." || exit 1
cmp docs/design/tokens.css ui/src/styles/tokens.css && echo "PASS G-18 tokens.css identical in docs/design and ui/src/styles"
if grep -rEi "https?://[a-z]|fonts\.googleapis|fonts\.gstatic|cdn\.|unpkg|jsdelivr|cdnjs" ui/dist | grep -v "w3.org\|xmlns" | head -3 | grep -q .; then echo "FAIL G-18 remote URL in ui/dist"; grep -rEoi "https?://[a-z0-9./_-]+" ui/dist | sort -u | head; else echo "PASS G-18 no remote URL in ui/dist (only the SVG namespace)"; fi
