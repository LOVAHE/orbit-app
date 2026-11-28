sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
have() { command -v "$1" >/dev/null 2>&1; }
TMO=
if have timeout && timeout 2 true >/dev/null 2>&1; then TMO=timeout; fi
show() {
  case "$1" in *.types|*_params|*/fastcgi.conf|*/koi-utf|*/koi-win|*/win-utf) return ;; esac
  if [ -r "$1" ]; then
    printf '#@file %s\n' "$1"
    sed -e 's/^@@/ @@/' -e '5000q' "$1" 2>/dev/null
    printf '\n'
  else
    printf '#@unreadable %s\n' "$1"
  fi
}
incs() {
  sed -n -e 's/#.*//' -e "s/^[[:space:]]*$1[[:space:]][[:space:]]*\\([^;[:space:]]*\\).*\$/\\1/p" "$2" 2>/dev/null | tr -d "\"'"
}
walk() {
  word=$1
  base=$2
  shift 2
  todo=$*
  seen=" "
  n=0
  while [ -n "$todo" ]; do
    set -f
    set -- $todo
    set +f
    f=$1
    shift
    todo=$*
    case "$seen" in *" $f "*) continue ;; esac
    seen="$seen$f "
    n=$((n + 1))
    [ "$n" -le 300 ] || break
    [ -f "$f" ] || continue
    show "$f"
    [ -r "$f" ] || continue
    if [ -n "$base" ]; then d=$base; else d=${f%/*}; fi
    incl=$(incs "$word" "$f")
    set -f
    set -- $incl
    set +f
    for inc in "$@"; do
      case "$inc" in /*) p=$inc ;; *) p=$d/$inc ;; esac
      for g in $p; do
        [ -f "$g" ] && todo="$todo $g"
      done
    done
  done
}
emit() {
  case "$2" in
    *"#@file "*) sec "sites.$1"; printf '%s\n' "$2" ;;
    *) err "sites.$1" needs_root ;;
  esac
}
NG= CA= AP= ANY=0
for pre in /etc/nginx /usr/local/etc/nginx; do
  [ -d "$pre" ] || continue
  ANY=1
  out=
  if [ -n "$TMO" ] && have nginx && [ "$pre" = /etc/nginx ]; then
    out=$($TMO 5 nginx -T 2>/dev/null | sed -e 's/^@@/ @@/' -e 's/^# configuration file \(.*\):$/#@file \1/') || out=
    case "$out" in *"#@file "*) ;; *) out= ;; esac
  fi
  if [ -z "$out" ]; then
    out=$(walk include "$pre" "$pre"/nginx.conf "$pre"/conf.d/*.conf "$pre"/sites-enabled/*)
  fi
  NG="$NG$out
"
done
[ "$ANY" = 1 ] && emit nginx "$NG"
ANY=0
for pre in /etc/caddy /usr/local/etc/caddy; do
  [ -d "$pre" ] || continue
  ANY=1
  CA="$CA$(walk import "" "$pre"/Caddyfile)
"
done
[ "$ANY" = 1 ] && emit caddy "$CA"
ANY=0
for pre in /etc/apache2 /etc/httpd /usr/local/etc/apache24; do
  [ -d "$pre" ] || continue
  ANY=1
  AP="$AP$(walk '[Ii]nclude[A-Za-z]*' "$pre" "$pre"/sites-enabled/* "$pre"/conf.d/*.conf "$pre"/Includes/*.conf "$pre"/extra/httpd-vhosts.conf)
"
done
[ "$ANY" = 1 ] && emit apache "$AP"
if [ -z "$NG$CA$AP" ]; then
  err sites absent
  printf '@@end\n'
  exit 0
fi
if [ -n "$TMO" ] && have openssl && have awk; then
  pairs=$(
    {
      printf '%s\n' "$NG" | awk '
        function flush(   i, n, a, p, k) { if (!tls) return; k = 0; for (p in ports) k++; if (!k) for (p in ap) { ports[p] = 1; host[p] = ap[p] }; n = split(names, a, " "); for (i = 1; i <= n; i++) for (p in ports) print host[p], p, a[i] }
        /^#@/ { next }
        { sub(/#.*/, ""); gsub(/[{};]/, " & ") }
        {
          for (i = 1; i <= NF; i++) {
            w = $i
            if (w == "{") {
              d++; blk[d] = st[1]
              if (st[1] == "server" && (d == 1 || blk[d - 1] == "http")) { inside = d; tls = 0; names = ""; delete ports; delete host; delete ap }
              ns = 0; continue
            }
            if (w == "}") { if (inside && d == inside) { flush(); inside = 0 }; if (d > 0) d--; ns = 0; continue }
            if (w == ";") {
              if (inside && d == inside) {
                if (st[1] == "server_name") for (j = 2; j <= ns; j++) names = names " " st[j]
                if (st[1] == "ssl" && st[2] == "on") tls = 1
                if (st[1] == "listen" && st[2] !~ /^unix:/) {
                  a = st[2]; h = "127.0.0.1"; q = a
                  if (a ~ /^\[/) { h = substr(a, 1, index(a, "]")); q = substr(a, index(a, "]") + 2) }
                  else if (a ~ /:/) { h = a; sub(/:[^:]*$/, "", h); q = a; sub(/^.*:/, "", q) }
                  if (h == "*" || h == "0.0.0.0" || h == "[::]" || h !~ /^[0-9.]+$|^\[[0-9a-fA-F:.]+\]$/) h = "127.0.0.1"
                  if (q !~ /^[0-9]+$/) q = 80
                  s = 0; for (j = 3; j <= ns; j++) if (st[j] == "ssl") s = 1
                  ap[q] = h
                  if (s) { tls = 1; ports[q] = 1; host[q] = h }
                }
              }
              ns = 0; continue
            }
            st[++ns] = w
          }
        }'
      printf '%s\n' "$CA" | awk '
        /^#@/ { next }
        { sub(/(^|[ \t])#.*/, "") }
        {
          line = $0; o = gsub(/\{/, "{", line); c = gsub(/\}/, "}", line)
          if (d == 0 && o > 0 && $1 != "{" && $1 !~ /^\(/) {
            for (i = 1; i <= NF && $i != "{"; i++) {
              a = $i; sub(/,$/, "", a)
              if (a ~ /^http:\/\//) continue
              sub(/^https:\/\//, "", a); sub(/\/.*/, "", a)
              p = 443; h = a
              if (a ~ /:[0-9]+$/) { p = a; sub(/^.*:/, "", p); h = a; sub(/:[0-9]+$/, "", h) }
              if (h == "" || p == 80 || h ~ /^\*/) continue
              print "127.0.0.1", p, h
            }
          }
          d += o - c; if (d < 0) d = 0
        }'
      printf '%s\n' "$AP" | awk '
        function flush(   i, n, a, p) { if (tls) { n = split(names, a, " "); for (i = 1; i <= n; i++) for (p in ports) print "127.0.0.1", p, a[i] } }
        /^#@/ { next }
        { sub(/^[ \t]*#.*/, "") }
        tolower($1) ~ /^<virtualhost/ { inv = 1; tls = 0; names = ""; delete ports
          for (i = 2; i <= NF; i++) { a = $i; sub(/>$/, "", a); if (a ~ /:[0-9]+$/) { sub(/^.*:/, "", a); ports[a] = 1 } } next }
        tolower($1) ~ /^<\/virtualhost/ { if (inv) flush(); inv = 0; next }
        inv && tolower($1) == "servername" { n2 = $2; sub(/^[a-z]+:\/\//, "", n2); sub(/:[0-9]+$/, "", n2); names = names " " n2 }
        inv && tolower($1) == "serveralias" { for (i = 2; i <= NF; i++) names = names " " $i }
        inv && tolower($1) == "sslengine" && tolower($2) == "on" { tls = 1 }'
    } | awk '$1 ~ /^[0-9.]+$|^\[[0-9a-fA-F:.]+\]$/ && $2 ~ /^[0-9]+$/ && $3 ~ /^[A-Za-z0-9][A-Za-z0-9.-]*$/ && $3 != "_" && !seen[$3 " " $2]++' | head -n 30
  )
  if [ -n "$pairs" ]; then
    sec "sites.certs"
    start=$(date +%s 2>/dev/null || printf 0)
    printf '%s\n' "$pairs" | while read -r h p n; do
      now=$(date +%s 2>/dev/null || printf 0)
      [ $((now - start)) -lt 30 ] || break
      printf '#@cert %s %s\n' "$n" "$p"
      $TMO 3 openssl s_client -connect "$h:$p" -servername "$n" </dev/null 2>/dev/null | $TMO 3 openssl x509 -noout -enddate -subject -issuer 2>/dev/null | sed 's/^@@/ @@/'
    done
  fi
fi
printf '@@end\n'
