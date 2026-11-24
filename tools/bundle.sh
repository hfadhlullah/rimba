#!/usr/bin/env bash
# Assemble target/bundle: the rimba binary, the CEF files (hard-linked, no copy) and ui/dist.
set -euo pipefail
cd "$(dirname "$0")/.."
profile="${1:-debug}"
rm -rf target/bundle && mkdir -p target/bundle
cp -al third_party/cef/. target/bundle/
cp -f "target/$profile/rimba" target/bundle/rimba
cp -r ui/dist target/bundle/ui
echo "bundle ready: target/bundle/rimba"
