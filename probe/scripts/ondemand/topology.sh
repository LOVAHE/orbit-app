sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
printf '@@frame %s\n' "$(date +%s 2>/dev/null || printf 0)"
if [ "$(uname -s 2>/dev/null)" != "Linux" ] || [ ! -d /sys/block ]; then
  err topo.blk absent
  printf '@@end\n'
  exit 0
fi
TMO=$(command -v timeout 2>/dev/null || true)
if [ -n "$TMO" ] && ! "$TMO" 5 true >/dev/null 2>&1; then
  TMO=""
fi
tmo() { if [ -n "$TMO" ]; then "$TMO" 15 "$@"; else "$@"; fi; }
rd() { v=""; [ -r "$1" ] && { read -r v < "$1"; } 2>/dev/null; [ -n "$v" ]; }
have() { command -v "$1" >/dev/null 2>&1; }
C=NAME,KNAME,PKNAME,TYPE,SIZE,FSTYPE,MOUNTPOINT,MODEL,ROTA,TRAN,UUID,LABEL
got=""
if have lsblk; then
  out=$(tmo lsblk -J -b -o "$C" 2>/dev/null) || out=""
  case "$out" in
    *blockdevices*) sec topo.lsblk; printf '%s\n' "$out"; got=json ;;
  esac
  if [ -z "$got" ]; then
    out=$(tmo lsblk -P -b -o "$C" 2>/dev/null) || out=$(tmo lsblk -P -b -o NAME,KNAME,PKNAME,TYPE,SIZE,FSTYPE,MOUNTPOINT,MODEL,ROTA 2>/dev/null) || out=$(tmo lsblk -P -b -o NAME,KNAME,TYPE,SIZE,FSTYPE,MOUNTPOINT,MODEL,ROTA 2>/dev/null) || out=""
    case "$out" in
      *KNAME=*) sec topo.pairs; printf '%s\n' "$out"; got=pairs ;;
    esac
  fi
fi
if [ "$got" != json ]; then
  sec topo.sys
  for b in /sys/block/*; do
    [ -d "$b" ] || continue
    n=${b##*/}
    case "$n" in ram*|zram*) continue ;; esac
    rd "$b/size" || v=0
    s=$v
    rd "$b/queue/rotational" || v=-
    printf 'd %s %s %s\n' "$n" "$s" "$v"
    rd "$b/device/model" && printf 'm %s %s\n' "$n" "$v"
    rd "$b/dm/name" && printf 'n %s %s\n' "$n" "$v"
    rd "$b/dm/uuid" && printf 't %s %s\n' "$n" "${v%%-*}"
    rd "$b/md/level" && printf 'l %s %s\n' "$n" "$v"
    for h in "$b"/holders/*; do [ -e "$h" ] && printf 'h %s %s\n' "${h##*/}" "$n"; done
    for p in "$b/$n"*; do
      [ -r "$p/partition" ] || continue
      q=${p##*/}
      rd "$p/size" || v=0
      printf 'p %s %s %s\n' "$q" "$n" "$v"
      for h in "$p"/holders/*; do [ -e "$h" ] && printf 'h %s %s\n' "${h##*/}" "$q"; done
    done
  done
fi
if [ -r /proc/swaps ]; then
  sec topo.swaps
  while read -r f rest; do
    case "$f" in /dev/*) printf '%s\n' "$f" ;; esac
  done < /proc/swaps
fi
if have zpool && [ -d /dev/disk ]; then
  sec topo.links
  for d in /dev/disk/by-id /dev/disk/by-partuuid /dev/disk/by-uuid /dev/disk/by-path /dev/disk/by-vdev; do
    [ -d "$d" ] || continue
    ls -l "$d" 2>/dev/null
  done
fi
lvm=""
for u in /sys/block/dm-*/dm/uuid; do
  rd "$u" || continue
  case "$v" in LVM-*) lvm=1; break ;; esac
done
if [ -n "$lvm" ] && [ -n "$TMO" ] && have vgs && have pvs && have lvs; then
  o=$("$TMO" 10 vgs --reportformat json --units b --nosuffix -o vg_name,vg_size,vg_free 2>/dev/null) || o=""
  case "$o" in *'"report"'*) sec topo.vgs; printf '%s\n' "$o" ;; esac
  o=$("$TMO" 10 pvs --reportformat json --units b --nosuffix -o pv_name,vg_name 2>/dev/null) || o=""
  case "$o" in *'"report"'*) sec topo.pvs; printf '%s\n' "$o" ;; esac
  o=$("$TMO" 10 lvs --reportformat json --units b --nosuffix -o lv_name,vg_name,lv_size,lv_dm_path 2>/dev/null) || o=""
  case "$o" in *'"report"'*) sec topo.lvs; printf '%s\n' "$o" ;; esac
fi
printf '@@end\n'
