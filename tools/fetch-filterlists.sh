#!/usr/bin/env bash
# Download EasyList and EasyPrivacy into ~/.local/share/rimba/filters/ (or $XDG_DATA_HOME).
set -euo pipefail
dir="${XDG_DATA_HOME:-$HOME/.local/share}/rimba/filters"
mkdir -p "$dir"
curl -fsSL https://easylist.to/easylist/easylist.txt -o "$dir/easylist.txt"
curl -fsSL https://easylist.to/easylist/easyprivacy.txt -o "$dir/easyprivacy.txt"
curl -fsSL https://easylist.to/easylist/fanboy-annoyance.txt -o "$dir/fanboy-annoyance.txt"
ls -la "$dir"
