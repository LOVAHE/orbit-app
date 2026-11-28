op=${1:-}
path=${2:-}
max=${3:-0}
case "$op" in
  list)
    [ -n "$path" ] || path=${HOME:-/}
    if ! cd -- "$path" 2>/dev/null; then
      printf 'ERR\tnodir\n'
      exit 0
    fi
    printf 'DIR\t%s\n' "$(pwd -P)"
    printf 'ID\t%s\t%s\n' "$(id -u 2>/dev/null)" "$(id -G 2>/dev/null)"
    find . -maxdepth 0 -printf '%y\t%Y\t%s\t%T@\t%m\t%U\t%G\t%u\t%g\t%f\0' 2>/dev/null
    find . -maxdepth 1 -mindepth 1 -printf '%y\t%Y\t%s\t%T@\t%m\t%U\t%G\t%u\t%g\t%f\0' 2>/dev/null | head -c 2000000
    ;;
  get)
    if [ ! -f "$path" ] || [ ! -r "$path" ]; then
      exit 3
    fi
    head -c "$max" -- "$path"
    ;;
  range)
    if [ ! -f "$path" ] || [ ! -r "$path" ]; then
      exit 3
    fi
    dd if="$path" bs=1048576 skip="${4:-0}" count="$max" 2>/dev/null
    ;;
  check)
    dst=${3:-}
    printf 'HOME\t%s\n' "${HOME:-}"
    printf 'HOME\t%s\n' "$(cd -- "${HOME:-/nonexistent}" 2>/dev/null && pwd -P)"
    if [ -L "$path" ]; then y=l; elif [ -d "$path" ]; then y=d; elif [ -f "$path" ]; then y=f; elif [ -e "$path" ]; then y=o; else y=n; fi
    printf 'TYPE\t%s\n' "$y"
    if [ "$y" = d ] && [ "${4:-0}" = 1 ]; then
      if cd -- "$path" 2>/dev/null && [ -r . ]; then
        t=
        command -v timeout >/dev/null 2>&1 && t="timeout 5"
        { $t find . ! -name . -print 2>/dev/null; printf '@@rc %s\n' "$?"; } | awk '/^@@rc /{r=$2;next}{n++}END{printf "COUNT\t%d\t%s\n",n,r}'
      else
        printf 'COUNT\t-\t1\n'
      fi
    fi
    if [ -n "$dst" ]; then
      if [ -e "$dst" ] || [ -L "$dst" ]; then printf 'DEST\t1\n'; else printf 'DEST\t0\n'; fi
    fi
    ;;
  size)
    size=$(stat -c %s -- "$path" 2>/dev/null) || size=0
    printf 'SIZE\t%s\n' "${size:-0}"
    ;;
esac
