LC_ALL=C
export LC_ALL
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
R=/proc
prop() { systemctl show -p "$1" -- "$2" 2>/dev/null | sed 's/^[A-Za-z]*=//'; }
name() { nm=$(cat "$R/$1/comm" 2>/dev/null | tr -c 'A-Za-z0-9._@:+\n-' '_'); nm=$(printf '%s' "$nm" | tr '\n' '_'); printf '%s' "${nm:--}"; }
sp=${SSH_CONNECTION##* }
case "$sp" in ''|*[!0-9]*) sp= ;; esac
hold() {
  [ -n "$sp" ] || return 1
  for i in $(cat "$R/net/tcp" "$R/net/tcp6" 2>/dev/null | awk -v p="$(printf ':%04X' "$sp")" '$4 == "0A" && substr($2, length($2) - 4) == p { print $10 }'); do
    ls -l "$R/$1/fd" 2>/dev/null | grep -q "socket:\[$i\]" && return 0
  done
  return 1
}
printf 'uid %s\n' "$(id -u 2>/dev/null)"
sd=0
if [ -d /run/systemd/system ] && command -v systemctl >/dev/null 2>&1; then
  sd=1
  echo systemd
fi
for b in nginx apachectl apache2ctl caddy certbot journalctl logrotate zfs zpool; do
  command -v "$b" >/dev/null 2>&1 && printf 'bin %s\n' "$b"
done
if [ "$sd" = 1 ]; then
  for u in nginx apache2 httpd caddy; do
    [ "$(prop LoadState "$u.service")" = loaded ] && printf 'unit %s\n' "$u"
  done
fi
for f in /etc/letsencrypt/renewal/*.conf; do
  [ -f "$f" ] || continue
  n=${f##*/}
  printf 'certbot %s\n' "${n%.conf}"
done
a="$HOME/.acme.sh"
if [ -f "$a/acme.sh" ] && [ -x "$a/acme.sh" ]; then
  printf 'acmesh %s\n' "$a/acme.sh"
  for d in "$a"/*/; do
    n=${d%/}
    n=${n##*/}
    case "$n" in
      *_ecc) b=${n%_ecc}; e=ecc ;;
      *) b=$n; e=rsa ;;
    esac
    [ -f "$d$b.conf" ] && printf 'acme %s %s\n' "$b" "$e"
  done
fi
b=$(command -v sshd 2>/dev/null) && printf 'sshd %s\n' "$b"
for f in /etc/caddy/Caddyfile /etc/logrotate.conf; do
  [ -f "$f" ] && printf 'file %s\n' "$f"
done
for m in /sys/block/md*/md/sync_action; do
  [ -f "$m" ] || continue
  n=${m#/sys/block/}
  printf 'md %s %s\n' "${n%%/*}" "$(cat "$m" 2>/dev/null)"
done
while [ $# -gt 0 ]; do
  case "$1" in
    pid)
      p=$2
      shift
      case "$p" in ''|*[!0-9]*) shift; continue ;; esac
      if [ -d "$R/$p" ]; then
        o=$(stat -c %u "$R/$p" 2>/dev/null)
        u=$(awk -F: '$2 == "" || $2 == "name=systemd" { print $3 }' "$R/$p/cgroup" 2>/dev/null | head -n 1)
        case "$u" in
          /system.slice/*.service) u=${u##*/} ;;
          /system.slice/*.service/*) u=${u#/system.slice/}; u=${u%%/*} ;;
          *) u=- ;;
        esac
        if [ "$u" != - ]; then
          m=-
          [ "$sd" = 1 ] && m=$(prop MainPID "$u")
          if [ "$m" != "$p" ]; then
            c=$(cat "$R/$p/comm" 2>/dev/null)
            case "$m" in ''|0|*[!0-9]*) u=- ;; *) [ -n "$c" ] && [ "$c" = "$(cat "$R/$m/comm" 2>/dev/null)" ] || u=- ;; esac
          fi
        fi
        s=$(tr '\n' ' ' 2>/dev/null < "$R/$p/stat" | awk '{ sub(/^.*\) /, ""); print $20 }')
        e=$(awk -v s="${s:-0}" -v h="$(getconf CLK_TCK 2>/dev/null || echo 100)" '{ e = $1 - s / h; if (e < 0) e = 0; printf "%d", e }' "$R/uptime" 2>/dev/null)
        q=$(tr '\n' ' ' 2>/dev/null < "$R/$p/stat" | awk '{ sub(/^.*\) /, ""); print $2 }')
        case "$q" in ''|*[!0-9]*) q=- ;; esac
        h=0
        hold "$p" && h=1
        printf 'proc %s %s %s %s %s %s %s %s %s\n' "$p" "${o:--}" "$u" "${s:--}" "${e:--}" "$q" "$h" "$(name "$p")" "$(name "$q")"
      fi
      ;;
    timer)
      t=$2
      shift
      [ "$sd" = 1 ] && printf 'timer %s %s\n' "$t" "$(prop Unit "$t")"
      ;;
    snaps)
      command -v zfs >/dev/null 2>&1 && zfs list -H -t snapshot -o name 2>/dev/null | sed 's/^/snap /'
      ;;
  esac
  shift
done
