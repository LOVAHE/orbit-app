sec() { printf '@@sec %s\n' "$1"; }
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
H=${HOME:-}
one() {
  [ -n "$2" ] && [ -f "$2" ] && [ -r "$2" ] || return 0
  sec "history.$1"
  t=$(stat -c %Y "$2" 2>/dev/null || stat -f %m "$2" 2>/dev/null || printf 0)
  printf '=%s\n' "$t"
  cap=1048576
  [ "$1" = fish ] && cap=2097152
  n=$(wc -c < "$2" 2>/dev/null || printf 0)
  head=1
  [ "${n:-0}" -gt "$cap" ] 2>/dev/null && head=2
  tail -c "$cap" "$2" 2>/dev/null | tail -n "+$head" | if [ "$1" = fish ]; then grep '^- cmd: '; else cat; fi | tail -n 2000 | LC_ALL=C awk -v cap=84000 'length($0) <= 4096 { n++; l[n] = $0 } END { s = 0; for (i = n; i > 0; i--) { s += length(l[i]) + 2; if (s > cap) break } for (j = i + 1; j <= n; j++) print ":" l[j] }'
}
if [ -n "$H" ]; then
  one bash "$H/.bash_history"
  z=""
  for f in "${ZDOTDIR:-$H}/.zsh_history" "$H/.zsh_history" "$H/.zhistory"; do
    if [ -f "$f" ] && [ -r "$f" ]; then z=$f; break; fi
  done
  one zsh "$z"
  one fish "${XDG_DATA_HOME:-$H/.local/share}/fish/fish_history"
fi
sec "history.tools"
for c in docker podman kubectl k3s microk8s helm systemctl journalctl git apt apt-get dnf yum apk pacman zypper snap flatpak nginx apachectl caddy zfs zpool btrfs lvs pct qm crontab ufw firewall-cmd nft iptables tmux screen vim nvim python3 pip node npm pnpm yarn cargo go make rsync curl wget ssh tar mysql psql redis-cli pm2 certbot; do
  command -v "$c" >/dev/null 2>&1 && printf '%s\n' "$c"
done
printf '@@end\n'
