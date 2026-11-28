sec() { printf '@@sec %s\n' "$1"; }
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
SS=0
if command -v ss >/dev/null 2>&1; then
  if out=$(ss -tulpnH 2>/dev/null); then
    SS=1
  elif out=$(ss -tulpn 2>/dev/null); then
    SS=1
    out=$(printf '%s\n' "$out" | sed 1d)
  fi
  if [ "$SS" = 1 ]; then
    sec "net.ss"
    [ -n "$out" ] && printf '%s\n' "$out" | sed 's/^[^[:alnum:]/]/ &/'
  fi
fi
sec "net.tcp"
cat /proc/net/tcp 2>/dev/null || true
sec "net.tcp6"
cat /proc/net/tcp6 2>/dev/null || true
if [ "$SS" = 0 ]; then
  sec "net.udp"
  cat /proc/net/udp 2>/dev/null || true
  sec "net.udp6"
  cat /proc/net/udp6 2>/dev/null || true
  sec "net.sockpids"
  ls -l /proc/[0-9]*/fd 2>/dev/null | while IFS= read -r l; do
    case "$l" in
      /proc/*/fd:)
        p="${l#/proc/}"
        p="${p%/fd:}"
        c=""
        ;;
      *'socket:['*)
        if [ -z "$c" ]; then
          { IFS= read -r c < "/proc/$p/comm"; } 2>/dev/null
          [ -n "$c" ] || c="?"
          printf 'P|%s|%s\n' "$p" "$c"
        fi
        i="${l##*socket:[}"
        printf 'S|%s\n' "${i%]}"
        ;;
    esac
  done
fi
printf '@@end\n'
