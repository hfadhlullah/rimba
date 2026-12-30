#!/usr/bin/env bash
# Stands in for the C compiler and the archiver in `tools/windows/check.sh`: writes the empty file
# it is asked for. A type check never links, so nothing reads them.
for a in "$@"; do
  case "$a" in
    -Fo*|/Fo*) : > "${a:3}" ;;
    -out:*|/OUT:*|/out:*|-OUT:*) : > "${a:5}" ;;
  esac
done
exit 0
