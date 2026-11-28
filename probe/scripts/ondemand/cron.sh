sec() { printf '@@sec %s\n' "$1"; }
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
U=$(id -un 2>/dev/null || true)
sec "cron.user"
ok=0
if command -v crontab >/dev/null 2>&1; then
  out=$(crontab -l 2>/dev/null) && ok=1
  [ "$ok" = 1 ] && printf '%s\n' "$out"
fi
if [ "$ok" = 0 ] && [ -n "$U" ]; then
  for f in /var/spool/cron/crontabs/$U /var/spool/cron/tabs/$U /var/spool/cron/$U /etc/crontabs/$U; do
    if [ -f "$f" ] && [ -r "$f" ]; then
      cat "$f" 2>/dev/null || true
      break
    fi
  done
fi
sec "cron.system"
for f in /etc/crontab /etc/cron.d/*; do
  if [ -f "$f" ] && [ -r "$f" ]; then
    printf '#@file %s\n' "$f"
    cat "$f" 2>/dev/null || true
    printf '\n'
  fi
done
sec "cron.spool"
for d in /etc/crontabs /var/spool/cron/crontabs /var/spool/cron/tabs /var/spool/cron; do
  [ -d "$d" ] && [ ! -L "$d" ] || continue
  for f in "$d"/*; do
    [ -f "$f" ] && [ -r "$f" ] || continue
    [ "${f##*/}" = "$U" ] && continue
    printf '#@file %s\n' "$f"
    cat "$f" 2>/dev/null || true
    printf '\n'
  done
done
if [ -f /etc/anacrontab ] && [ -r /etc/anacrontab ]; then
  sec "cron.anacron"
  cat /etc/anacrontab 2>/dev/null || true
fi
if command -v systemctl >/dev/null 2>&1; then
  sec "cron.timers"
  names=$(systemctl list-units --type=timer --all --no-legend --plain 2>/dev/null | awk '{print $1}' | grep '\.timer$' | head -n 200)
  if [ -n "$names" ]; then
    systemctl show $names -p Id -p Description -p ActiveState -p NextElapseUSecRealtime -p LastTriggerUSec -p Unit 2>/dev/null || true
  fi
fi
printf '@@end\n'
