PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
TMO=$(command -v timeout 2>/dev/null || true)
if [ -n "$TMO" ] && ! "$TMO" 5 true >/dev/null 2>&1; then
  TMO=""
fi
JD=""
if command -v journalctl >/dev/null 2>&1; then
  for d in /var/log/journal /run/log/journal; do
    if [ -d "$d" ]; then
      JD="$d"
      break
    fi
  done
fi
if [ -n "$JD" ]; then
  G=$(id -nG 2>/dev/null)
  set -- $(ls -ld "$JD" 2>/dev/null)
  JG="${4:-systemd-journal}"
  case "$JG" in root|'') JG=systemd-journal ;; esac
  case " $G " in
    *" systemd-journal "*|*" adm "*|*" wheel "*|*" root "*|*" $JG "*) ;;
    *) [ "$(id -u 2>/dev/null)" = 0 ] || printf '@@err space.journal needs_group:%s\n' "$JG" ;;
  esac
  set --
  [ -n "$TMO" ] && set -- "$TMO" 10
  printf '@@sec space.journal\n'
  "$@" journalctl --disk-usage 2>/dev/null || true
  printf '@@sec space.oldest\n'
  "$@" journalctl --no-pager -o json --output-fields=PRIORITY 2>/dev/null | head -n 1
fi
if [ -d /var/log ]; then
  set --
  [ -n "$TMO" ] && set -- "$TMO" 20
  out=$("$@" du -sk /var/log 2>/dev/null)
  rc=$?
  printf '@@sec space.files\n'
  [ -n "$out" ] && printf '%s\n' "$out"
  printf 'status %s\n' "$rc"
fi
printf '@@end\n'
