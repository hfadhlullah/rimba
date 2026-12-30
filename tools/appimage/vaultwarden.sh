#!/bin/sh
# Starts Vaultwarden (vaultwarden.bin, unmodified). It needs OpenSSL 3, which systems that moved
# to OpenSSL 4 do not install by default.
here=${0%/*}
. "$here/../libs.sh"
use_fallback_libs "$here/../fallback" "$here/vaultwarden.bin"
exec "$here/vaultwarden.bin" "$@"
