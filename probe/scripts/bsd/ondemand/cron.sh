sec() { printf '@@sec %s\n' "$1"; }
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
sec "cron.user"
crontab -l 2>/dev/null </dev/null || true
sec "cron.system"
for f in /etc/crontab /etc/cron.d/* /usr/local/etc/cron.d/*; do
  if [ -f "$f" ] && [ -r "$f" ]; then
    printf '#@file %s\n' "$f"
    cat "$f" 2>/dev/null || true
    printf '\n'
  fi
done
printf '@@end\n'
