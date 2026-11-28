exec 2>/dev/null
LC_ALL=C
export LC_ALL
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin:/usr/local/bin"
export PATH
T=
if timeout 5 true >/dev/null 2>&1; then T="timeout 10"; fi
MAX=262144
nl='
'
op=${1:-}
[ $# -gt 0 ] && shift
head_out() {
  printf '@@cfg %s %s %s %s %s\t%s\n' "$1" "$2" "$3" "$4" "$5" "$6"
}
take1() {
  p=$1
  if [ ! -f "$p" ]; then
    head_out absent 0 0 - 0 "$p"
    return
  fi
  st=$(stat -L -c '%Y %a' "$p" 2>/dev/null || stat -L -f '%m %Lp' "$p" 2>/dev/null)
  case "$st" in
    *[!0-9\ ]*|'') st="0 -" ;;
  esac
  mt=${st%% *}
  mo=${st##* }
  if [ ! -r "$p" ]; then
    head_out unreadable 0 "$mt" "$mo" 0 "$p"
    return
  fi
  sz=$($T wc -c < "$p")
  sz=${sz##* }
  case "$sz" in
    ''|*[!0-9]*) head_out failed 0 "$mt" "$mo" 0 "$p"; return ;;
  esac
  if [ "$sz" -gt "$MAX" ]; then
    head_out too_big "$sz" "$mt" "$mo" 0 "$p"
    return
  fi
  raw=$($T head -c "$MAX" < "$p" | wc -c)
  txt=$($T head -c "$MAX" < "$p" | tr -d '\000' | wc -c)
  if [ "${raw##* }" != "${txt##* }" ]; then
    head_out binary "$sz" "$mt" "$mo" 0 "$p"
    return
  fi
  if c=$($T head -c "$MAX" < "$p" && printf x); then
    c=${c%x}
    head_out ok "${#c}" "$mt" "$mo" "${#c}" "$p"
    printf '%s\n' "$c"
  else
    head_out failed "$sz" "$mt" "$mo" 0 "$p"
  fi
}
case "$op" in
  list)
    B=${1:-}
    case "$B" in ''|*[!0-9]*) exit 0 ;; esac
    shift
    tab=$(printf '\t')
    if stat -c %s / >/dev/null 2>&1; then
      S=-c
      F="%f %s %u %g %Y %U %G$tab%n"
    else
      S=-f
      F="%Xp %z %u %g %m %Su %Sg$tab%N"
    fi
    printf '@@me %s %s\n' "$(id -u)" "$(id -G | tr ' ' ,)"
    for p in "$@"; do
      case "$p" in /*) ;; *) continue ;; esac
      case "$p" in *"$nl"*) continue ;; esac
      [ -e "$p" ] || [ -L "$p" ] || continue
      $T find "$p" \( -path "*$nl*" -prune \) -o \( -type f -exec stat $S "f $F" {} + \) -o \( -type l -exec stat -L $S "l $F" {} + \) -o \( -type d -exec stat $S "d $F" {} + \)
    done | head -n "$((B + 1))"
    if command -v crontab >/dev/null 2>&1; then
      if $T crontab -l >/dev/null 2>&1; then printf 't\tcrontab\n'; fi
    fi
    if command -v docker >/dev/null 2>&1; then
      set -f
      $T docker ps --format '{{.Label "com.docker.compose.project.config_files"}}' 2>/dev/null | head -n 100 | while IFS= read -r line; do
        IFS=,
        for c in $line; do
          case "$c" in /*) ;; *) continue ;; esac
          [ -f "$c" ] && stat -L $S "c $F" "$c"
        done
        IFS='
'
      done
      set +f
    fi
    ;;
  open)
    p=${1:-}
    case "$p" in /*) ;; *) exit 0 ;; esac
    case "$p" in *"$nl"*) exit 0 ;; esac
    r=$(realpath "$p" 2>/dev/null || readlink -f "$p" 2>/dev/null)
    if [ -z "$r" ]; then
      [ -L "$p" ] && exit 0
      r=$p
    fi
    case "$r" in *"$nl"*) exit 0 ;; esac
    ids=$(stat -L -c '%u %g' "$r" 2>/dev/null || stat -L -f '%u %g' "$r" 2>/dev/null)
    names=$(stat -L -c '%U:%G' "$r" 2>/dev/null || stat -L -f '%Su:%Sg' "$r" 2>/dev/null)
    mode=$(stat -L -c '%a' "$r" 2>/dev/null || stat -L -f '%OMp%OLp' "$r" 2>/dev/null)
    fw=0
    dw=0
    [ -w "$r" ] && fw=1
    d=${r%/*}
    [ -n "$d" ] || d=/
    [ -w "$d" ] && [ -x "$d" ] && dw=1
    printf '@@edit\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' "${ids% *}" "${ids#* }" "$mode" "$(id -u)" "$(id -G | tr ' ' ,)" "$fw" "$dw" "$HOME" "$names" "$r"
    take1 "$r"
    ;;
esac
