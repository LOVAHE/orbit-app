sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
case "$(uname -s 2>/dev/null)" in
  Linux|'') ;;
  *)
    err "fw.have" "absent"
    printf '@@end\n'
    exit 0
    ;;
esac
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
LC_ALL=C
export LC_ALL
unset LANGUAGE
have() { command -v "$1" >/dev/null 2>&1; }
TMO=0
have timeout && timeout 5 true >/dev/null 2>&1 && TMO=1
tmo() { if [ "$TMO" = 1 ]; then timeout 15 "$@"; else "$@"; fi; }
ROOT=0
[ "$(id -u 2>/dev/null)" = 0 ] && ROOT=1
SUDO=0
[ "$ROOT" = 0 ] && have sudo && SUDO=1
[ "${1:-}" = nosudo ] && SUDO=0
grab() {
  name=$1
  shift
  if out=$(tmo "$@" 2>/dev/null </dev/null) && [ -n "$out" ]; then
    sec "$name"
    VIA=user
    printf '#@via user\n%s\n' "$out"
    return 0
  fi
  if [ "$SUDO" = 1 ] && out=$(tmo sudo -n "$@" 2>/dev/null </dev/null) && [ -n "$out" ]; then
    sec "$name"
    VIA=sudo
    printf '#@via sudo\n%s\n' "$out"
    return 0
  fi
  if [ "$ROOT" = 1 ]; then err "$name" "failed"; else err "$name" "needs_root"; fi
  return 1
}
svcs() {
  printf '%s\n' "$1" | awk -v keep=" $2 " '
    /^[^ \t]/ { name = $1; use = (index($0, "active") > 0 || index($0, "default") > 0 || index(keep, " " name " ") > 0); next }
    /^[ \t]+(interfaces|sources):/ { if (NF > 1) use = 1; next }
    /^[ \t]+services:/ { if (use) for (i = 2; i <= NF; i++) print $i }
  ' | grep -E '^[A-Za-z0-9_-]+$' | sort -u | head -n 16
}
info() {
  name=$1
  list=$2
  shift 2
  sec "$name"
  printf '#@via %s\n' "$VIA"
  for s in $list; do
    if [ "$VIA" = sudo ]; then tmo sudo -n "$@" --info-service="$s" 2>/dev/null </dev/null; else tmo "$@" --info-service="$s" 2>/dev/null </dev/null; fi
  done
}
sec "fw.have"
for c in ufw firewall-cmd nft iptables ip6tables; do
  have "$c" && printf '%s\n' "$c"
done
if have systemctl; then
  sec "fw.units"
  for u in ufw firewalld nftables; do
    s=$(tmo systemctl is-active "$u" 2>/dev/null </dev/null)
    printf '%s %s\n' "$u" "${s:-unknown}"
  done
  sec "fw.boot"
  for u in ufw firewalld; do
    s=$(tmo systemctl is-enabled "$u" 2>/dev/null </dev/null)
    printf '%s %s\n' "$u" "${s:-unknown}"
  done
fi
DONE=0
if have ufw; then
  if [ -r /etc/ufw/ufw.conf ]; then
    sec "ufw.conf"
    grep '^ENABLED=' /etc/ufw/ufw.conf 2>/dev/null || true
  fi
  if [ -r /etc/default/ufw ]; then
    sec "ufw.default"
    grep '^DEFAULT_[A-Z]*_POLICY=' /etc/default/ufw 2>/dev/null || true
  fi
  if [ -r /etc/ufw/user.rules ]; then
    sec "ufw.user"
    printf '#@family v4\n'
    grep '^### tuple ###' /etc/ufw/user.rules 2>/dev/null || true
    if [ -r /etc/ufw/user6.rules ]; then
      printf '#@family v6\n'
      grep '^### tuple ###' /etc/ufw/user6.rules 2>/dev/null || true
    fi
  fi
  if grab "ufw.status" ufw status verbose; then
    case "$out" in
      *"Status: active"*) DONE=1 ;;
    esac
  fi
  if [ "$DONE" = 0 ] && [ ! -r /etc/ufw/user.rules ]; then
    grab "ufw.added" ufw show added
  fi
fi
if [ "$DONE" = 0 ] && have firewall-cmd; then
  if grab "firewalld.zones" firewall-cmd --list-all-zones; then
    DONE=1
    zones=$out
    live=$(printf '%s\n' "$zones" | awk '/^[^ \t]/ && /active|default/ { print $1 }' | tr '\n' ' ')
    info "firewalld.svc" "$(svcs "$zones" "")" firewall-cmd
    if grab "firewalld.perm" firewall-cmd --permanent --list-all-zones; then
      info "firewalld.psvc" "$(svcs "$out" "$live")" firewall-cmd --permanent
    fi
  elif have firewall-offline-cmd && ! { have systemctl && [ "$(tmo systemctl is-active firewalld 2>/dev/null </dev/null)" = active ]; }; then
    if grab "firewalld.offline" firewall-offline-cmd --list-all-zones; then
      zones=$out
      grab "firewalld.offdef" firewall-offline-cmd --get-default-zone
      info "firewalld.svc" "$(svcs "$zones" "$out")" firewall-offline-cmd
    fi
  fi
fi
if [ "$DONE" = 0 ]; then
  if have nft; then
    grab "nft.json" nft -j list ruleset
    if [ -r /etc/nftables.conf ]; then
      sec "nft.conf"
      head -c 262144 /etc/nftables.conf 2>/dev/null || true
    fi
  fi
  if have iptables; then
    grab "ipt.v4" iptables -S
  fi
  if have ip6tables; then
    grab "ipt.v6" ip6tables -S
  fi
fi
printf '@@end\n'
