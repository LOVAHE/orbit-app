sec() { printf '@@sec %s\n' "$1"; }
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
if command -v sockstat >/dev/null 2>&1; then
  sec "net.ss"
  sockstat -46l 2>/dev/null </dev/null | awk '
    NR == 1 && $1 == "USER" { next }
    NF >= 6 {
      p = $5
      if (p ~ /^tcp/) { p = "tcp"; s = "LISTEN" } else if (p ~ /^udp/) { p = "udp"; s = "UNCONN" } else next
      six = ($5 ~ /6$/)
      la = $6
      lp = la; sub(/.*:/, "", lp)
      la = substr(la, 1, length(la) - length(lp) - 1)
      if (la == "*") la = six ? "[::]" : "0.0.0.0"
      else if (la ~ /:/) la = "[" la "]"
      u = ""
      if ($2 != "?" && $3 ~ /^[0-9]+$/) u = sprintf(" users:((\"%s\",pid=%s,fd=%s))", $2, $3, $4)
      printf "%s %s 0 0 %s:%s %s%s\n", p, s, la, lp, ($7 == "" ? "*:*" : $7), u
    }'
else
  sec "net.ss"
  netstat -an 2>/dev/null </dev/null | awk '
    $1 ~ /^tcp/ && $NF == "LISTEN" { a = $4; sub(/\.[0-9]+$/, "", a); p = $4; sub(/.*\./, "", p); printf "tcp LISTEN 0 0 %s:%s *:*\n", a, p }
    $1 ~ /^udp/ && NF >= 5 { a = $4; sub(/\.[0-9*]+$/, "", a); p = $4; sub(/.*\./, "", p); if (p ~ /^[0-9]+$/) printf "udp UNCONN 0 0 %s:%s *:*\n", a, p }'
fi
printf '@@end\n'
