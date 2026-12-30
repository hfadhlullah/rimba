# Sourced by AppRun and by the vaultwarden launcher (POSIX sh, builtins only: the launcher runs
# with an empty environment).
#
# use_fallback_libs <fallback dir> <program>: ask the system's loader which libraries the program
# lacks, and add only those from the fallback directory to LD_LIBRARY_PATH. A library the system
# has is never replaced. What no one has is left in $MISSING.
use_fallback_libs() {
  _dir=$1 _prog=$2 _round=0
  while [ $_round -lt 12 ]; do
    _round=$((_round + 1)) _added= MISSING=
    _list=$(LD_TRACE_LOADED_OBJECTS=1 "$_prog" 2>/dev/null)
    while read -r _name _arrow _where _rest; do
      [ "$_arrow $_where" = "=> not" ] || continue
      case "$MISSING " in *" $_name "*) continue ;; esac
      MISSING="$MISSING $_name"
      for _f in "$_dir"/*/"$_name"; do
        [ -e "$_f" ] || continue
        case ":${LD_LIBRARY_PATH:-}:" in *":${_f%/*}:"*) continue ;; esac
        LD_LIBRARY_PATH="${LD_LIBRARY_PATH:+$LD_LIBRARY_PATH:}${_f%/*}"
        export LD_LIBRARY_PATH
        _added=1
      done
    done <<EOF
$_list
EOF
    [ -n "$_added" ] || return 0
  done
}
