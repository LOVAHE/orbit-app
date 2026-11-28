sec() { printf '@@sec %s\n' "$1"; }
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
sec "where"
if command -v curl >/dev/null 2>&1; then
  curl -fsS -m 4 https://www.cloudflare.com/cdn-cgi/trace 2>/dev/null | grep -E '^(colo|loc)=' || true
elif command -v wget >/dev/null 2>&1; then
  wget -q -T 4 -O - https://www.cloudflare.com/cdn-cgi/trace 2>/dev/null | grep -E '^(colo|loc)=' || true
fi
printf '@@end\n'
