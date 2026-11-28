INTERVAL_MS="${1:-2000}"
ONCE="${2:-0}"
SLOW_SECS="${3:-10}"
INV_SECS="${4:-60}"
SENS_SECS="${5:-3}"
case "$INTERVAL_MS" in
  ''|*[!0-9]*) INTERVAL_MS=2000 ;;
esac
case "$SLOW_SECS" in
  ''|*[!0-9]*) SLOW_SECS=10 ;;
esac
case "$INV_SECS" in
  ''|*[!0-9]*) INV_SECS=60 ;;
esac
case "$SENS_SECS" in
  ''|*[!0-9]*) SENS_SECS=3 ;;
esac
AUTO=0
if [ "$INTERVAL_MS" -eq 0 ]; then
  AUTO=1
  INTERVAL_MS=1000
fi
[ "$INTERVAL_MS" -lt 200 ] && INTERVAL_MS=200
[ "$INTERVAL_MS" -gt 300000 ] && INTERVAL_MS=300000

PATH="$PATH:/usr/local/sbin:/usr/sbin:/sbin"
export PATH
HAS_AWK=$(command -v awk 2>/dev/null || true)
HAS_IP=$(command -v ip 2>/dev/null || true)
HAS_ZPOOL=$(command -v zpool 2>/dev/null || true)
HAS_ZFS=$(command -v zfs 2>/dev/null || true)
HAS_NVIDIA=$(command -v nvidia-smi 2>/dev/null || true)
HAS_SYSTEMCTL=$(command -v systemctl 2>/dev/null || true)
HAS_TIMEDATE=$(command -v timedatectl 2>/dev/null || true)
HAS_RCSTATUS=$(command -v rc-status 2>/dev/null || true)
HAS_SV=$(command -v sv 2>/dev/null || true)
HAS_DOCKER=$(command -v docker 2>/dev/null || true)
HAS_PODMAN=$(command -v podman 2>/dev/null || true)
HAS_VNSTAT=$(command -v vnstat 2>/dev/null || true)
TMO=$(command -v timeout 2>/dev/null || true)
if [ -n "$TMO" ] && ! "$TMO" 5 true >/dev/null 2>&1; then
  TMO=""
fi
ZFS_JSON=""

sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
nomark() { sed 's/^[^[:alnum:]/]/ &/'; }
catf() {
  if [ -r "$2" ]; then
    sec "$1"
    cat "$2" 2>/dev/null || true
    printf '\n'
  elif [ -e "$2" ]; then
    err "$1" "permission_denied"
  fi
}
lim() {
  if [ -n "$TMO" ]; then
    "$TMO" 5 "$@"
  else
    "$@"
  fi
}
rd() {
  eval "$1=''"
  [ -r "$2" ] || return 0
  { IFS= read -r "$1" < "$2"; } 2>/dev/null
  return 0
}
kvf() {
  for f in "$@"; do
    [ -r "$f" ] || continue
    rd v "$f"
    printf '%s=%s\n' "$f" "$v"
  done
}

zfs_mode() {
  [ -n "$ZFS_JSON" ] && return 0
  ZFS_JSON=0
  if [ -n "$HAS_ZPOOL" ]; then
    zv=$($HAS_ZPOOL --version 2>/dev/null | head -n 1 || true)
    case "$zv" in
      *zfs-2.[3-9]*|*zfs-[3-9].*) ZFS_JSON=1 ;;
    esac
  fi
}
stamp() {
  ts=$(date +%s.%3N 2>/dev/null || date +%s 2>/dev/null || printf '0')
  case "$ts" in
    *N) ts=$(date +%s 2>/dev/null || printf '0') ;;
  esac
  printf '@@frame %s\n' "$ts"
}
fin() { printf '@@end\n'; }

emit_core() {
  if [ -r /proc/stat ]; then
    sec "cpu.stat"
    if [ -n "$HAS_AWK" ]; then
      awk '/^(intr|softirq) /{print $1, $2; next} 1' /proc/stat 2>/dev/null || true
    else
      sed -e 's/^intr \([0-9]*\).*/intr \1/' -e 's/^softirq \([0-9]*\).*/softirq \1/' /proc/stat 2>/dev/null || true
    fi
  fi
  catf "load" "/proc/loadavg"
  catf "uptime" "/proc/uptime"
  catf "mem.info" "/proc/meminfo"
  catf "psi.cpu" "/proc/pressure/cpu"
  catf "psi.mem" "/proc/pressure/memory"
  if [ -r /proc/net/dev ]; then
    sec "net.dev"
    if [ -n "$HAS_AWK" ]; then
      awk 'NR>2{$1=$1; print}' /proc/net/dev 2>/dev/null || true
    else
      sed '1,2d' /proc/net/dev 2>/dev/null || true
    fi
  fi
  if [ -r /proc/net/snmp ]; then
    sec "net.snmp"
    grep -E '^(Tcp|Udp):' /proc/net/snmp 2>/dev/null || true
  fi
  if [ -r /proc/net/netstat ] && [ -n "$HAS_AWK" ]; then
    sec "net.netstat"
    awk '/^TcpExt:/{ if (!h) { for (i = 2; i <= NF; i++) n[i] = $i; h = 1 } else { a = "TcpExt:"; b = "TcpExt:"; for (i = 2; i <= NF; i++) if (n[i] ~ /^(ListenOverflows|ListenDrops|TCPTimeouts|TCPSynRetrans)$/) { a = a " " n[i]; b = b " " $i } print a; print b } }' /proc/net/netstat 2>/dev/null || true
  fi
  if [ -r /proc/diskstats ]; then
    sec "disk.stats"
    if [ -n "$HAS_AWK" ]; then
      awk '$3 !~ /^(loop|ram)[0-9]/' /proc/diskstats 2>/dev/null || true
    else
      grep -Ev '^ *[0-9]+ +[0-9]+ (loop|ram)[0-9]' /proc/diskstats 2>/dev/null || true
    fi
  fi
  catf "file.nr" "/proc/sys/fs/file-nr"

  if [ -r /proc/vmstat ]; then
    sec "vmstat"
    grep -E '^(pswpin|pswpout) ' /proc/vmstat 2>/dev/null || true
  fi

  if [ -r /proc/sys/net/netfilter/nf_conntrack_count ] && [ -r /proc/sys/net/netfilter/nf_conntrack_max ]; then
    sec "conntrack"
    rd cc /proc/sys/net/netfilter/nf_conntrack_count
    rd cm /proc/sys/net/netfilter/nf_conntrack_max
    printf 'count=%s\nmax=%s\n' "${cc:-0}" "${cm:-0}"
  fi

  if [ -r /sys/fs/cgroup/memory.current ]; then
    sec "cgroup.v2"
    for f in memory.current memory.max cpu.max cpu.stat; do
      if [ -r "/sys/fs/cgroup/$f" ]; then
        printf '%s=%s\n' "$f" "$(tr '\n' ' ' < "/sys/fs/cgroup/$f" 2>/dev/null || true)"
      fi
    done
  fi

  if [ -r /proc/spl/kstat/zfs/arcstats ]; then
    sec "zfs.arc"
    awk '$1 ~ /^(size|c|c_min|c_max|hits|misses|mru_size|mfu_size|l2_size|l2_hits|l2_misses)$/' /proc/spl/kstat/zfs/arcstats 2>/dev/null || true
  fi
}

emit_hwmeta() {
  if [ -d /sys/class/hwmon ]; then
    sec "hwmon.meta"
    kvf /sys/class/hwmon/hwmon*/name /sys/class/hwmon/hwmon*/device/model /sys/class/hwmon/hwmon*/temp*_label /sys/class/hwmon/hwmon*/temp*_max /sys/class/hwmon/hwmon*/temp*_crit /sys/class/hwmon/hwmon*/fan*_label
  fi
}

emit_sensors() {
  if [ -d /sys/class/hwmon ]; then
    sec "hwmon"
    kvf /sys/class/hwmon/hwmon*/temp*_input /sys/class/hwmon/hwmon*/fan*_input
  fi

  if [ -d /sys/class/thermal ]; then
    sec "thermal"
    kvf /sys/class/thermal/thermal_zone*/type /sys/class/thermal/thermal_zone*/temp
  fi

  if [ -d /sys/class/drm ]; then
    sec "gpu.drm"
    for d in /sys/class/drm/card[0-9] /sys/class/drm/card[0-9][0-9]; do
      [ -d "$d/device" ] || continue
      kvf "$d/device/vendor" "$d/device/device" "$d/device/gpu_busy_percent" "$d/device/mem_info_vram_used" "$d/device/mem_info_vram_total" "$d/gt_cur_freq_mhz" "$d/gt_max_freq_mhz" "$d/gt/gt0/rps_cur_freq_mhz" "$d/gt/gt0/rps_max_freq_mhz"
      if [ -r "$d/device/pp_dpm_sclk" ]; then
        printf '%s/device/pp_dpm_sclk=%s\n' "$d" "$(tr '\n' ';' < "$d/device/pp_dpm_sclk" 2>/dev/null || true)"
      fi
    done
  fi

  if [ -n "$HAS_NVIDIA" ]; then
    sec "gpu.nvidia"
    lim $HAS_NVIDIA --query-gpu=name,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,clocks.current.graphics,fan.speed --format=csv,noheader,nounits 2>/dev/null || true
  fi
}

emit_slow() {
  zfs_mode
  if [ -n "$HAS_NVIDIA" ]; then
    sec "gpu.nvidia.procs"
    lim $HAS_NVIDIA --query-compute-apps=pid,process_name,used_memory --format=csv,noheader,nounits 2>/dev/null | nomark || true
  fi
  sec "cpu.freq"
  kvf /sys/devices/system/cpu/cpu[0-9]*/cpufreq/scaling_cur_freq

  catf "md.stat" "/proc/mdstat"

  if [ -n "$HAS_AWK" ]; then
    sec "tcp.states"
    awk 'FNR>1{c[$4]++} END{for(k in c) printf "%s %d\n", k, c[k]}' /proc/net/tcp /proc/net/tcp6 2>/dev/null || true
  fi

  if [ -n "$HAS_ZPOOL" ]; then
    if [ "$ZFS_JSON" -eq 1 ]; then
      sec "zfs.list.json"
      lim $HAS_ZPOOL list -j --json-int 2>/dev/null || true
      sec "zfs.status.json"
      lim $HAS_ZPOOL status -j --json-int 2>/dev/null || true
    else
      sec "zfs.list.text"
      lim $HAS_ZPOOL list -Hp -o name,size,alloc,free,frag,cap,dedup,health 2>/dev/null || true
      sec "zfs.status.text"
      lim $HAS_ZPOOL status -p 2>/dev/null || true
    fi
    if [ -d /proc/spl/kstat/zfs ]; then
      sec "zfs.objset"
      awk 'FNR==1{print "FILE:" FILENAME} /^(dataset_name|reads|writes|nread|nwritten) /' /proc/spl/kstat/zfs/*/objset-* 2>/dev/null || true
    fi
  fi

  if [ -n "$HAS_SYSTEMCTL" ]; then
    sec "services.failed"
    lim $HAS_SYSTEMCTL list-units --failed --no-legend --plain 2>/dev/null || true
  elif [ -n "$HAS_RCSTATUS" ] && [ -e /run/openrc/softlevel ]; then
    sec "services.failed"
    lim $HAS_RCSTATUS -C 2>/dev/null | while read -r n o st c _r; do
      [ "$o" = "[" ] || continue
      case "$st" in
        stopped|crashed|failed) printf '%s loaded failed %s OpenRC\n' "$n" "$st" ;;
      esac
    done
  elif [ -n "$HAS_SV" ] && [ -d /run/runit ]; then
    svd=""
    for d in /var/service /run/runit/service /etc/service /service; do
      if [ -d "$d" ]; then
        svd="$d"
        break
      fi
    done
    if [ -n "$svd" ]; then
      out=$(lim $HAS_SV status "$svd"/* 2>&1)
      case "$out" in
        *"access denied"*) err "services.failed" "needs_root" ;;
        *)
          sec "services.failed"
          printf '%s\n' "$out" | while IFS= read -r l; do
            case "$l" in
              "down: "*"normally up"*|"fail: "*)
                n="${l#*: }"
                n="${n%%:*}"
                printf '%s loaded failed %s runit\n' "${n##*/}" "${l%%:*}"
                ;;
            esac
          done
          ;;
      esac
    fi
  fi
  if [ -d /sys/fs/cgroup/system.slice ]; then
    sec "services.cgroup"
    for u in /sys/fs/cgroup/system.slice/*.service; do
      [ -d "$u" ] || continue
      rd mc "$u/memory.current"
      cu=0
      if [ -r "$u/cpu.stat" ]; then
        { read -r _k cu < "$u/cpu.stat"; } 2>/dev/null || cu=0
      fi
      printf '%s|%s|%s\n' "${u##*/}" "${mc:-0}" "${cu:-0}"
    done
  fi

  sec "system.meta"
  if [ -n "$HAS_TIMEDATE" ]; then
    $HAS_TIMEDATE show -p NTPSynchronized 2>/dev/null || true
  fi
  [ -f /var/run/reboot-required ] && printf 'reboot_required=1\n' || printf 'reboot_required=0\n'
  who 2>/dev/null | sed 's/^/who=/' || true
}

emit_fs() {
  sec "fs.df"
  lim df -kP 2>/dev/null | nomark || true
  sec "fs.dfi"
  lim df -iP 2>/dev/null | nomark || true
  if [ -r /proc/self/mounts ]; then
    sec "fs.mounts"
    if [ -n "$HAS_AWK" ]; then
      awk '$3 !~ /^(tmpfs|devtmpfs|proc|sysfs|cgroup|cgroup2|nsfs|mqueue|hugetlbfs|debugfs|tracefs|securityfs|pstore|efivarfs|autofs|fusectl|configfs|binfmt_misc|rpc_pipefs|devpts|overlay)$/' /proc/self/mounts 2>/dev/null || true
    else
      grep -Ev '^[^ ]+ [^ ]+ (tmpfs|devtmpfs|proc|sysfs|cgroup|cgroup2|nsfs|mqueue|hugetlbfs|debugfs|tracefs|securityfs|pstore|efivarfs|autofs|fusectl|configfs|binfmt_misc|rpc_pipefs|devpts|overlay) ' /proc/self/mounts 2>/dev/null || true
    fi
  fi
}

emit_inv() {
  zfs_mode
  emit_hwmeta

  sec "blk.info"
  for b in /sys/block/*; do
    [ -d "$b" ] || continue
    rd sz "$b/size"
    rd rot "$b/queue/rotational"
    rd mod "$b/device/model"
    printf '%s|%s|%s|%s\n' "${b##*/}" "${sz:-0}" "${rot:-0}" "$mod"
  done

  sec "net.inv"
  if [ -n "$HAS_AWK" ]; then
    ls -l /sys/class/net 2>/dev/null | awk '$(NF-1)=="->"{t=$NF; if (t ~ /\/virtual\//) t="virtual"; print "L|" $(NF-2) "|" t}' || true
    ls -l /sys/class/net/*/master 2>/dev/null | awk '$(NF-1)=="->"{n=split($(NF-2),a,"/"); m=split($NF,b,"/"); print "M|" a[n-1] "|" b[m]}' || true
    if [ -n "$HAS_IP" ]; then
      $HAS_IP -o link show type veth 2>/dev/null | awk -F': ' '{split($2,a,"@"); print "K|" a[1] "|veth"}' || true
    fi
  else
    for n in /sys/class/net/*; do
      [ -L "$n" ] || continue
      t=$(readlink "$n" 2>/dev/null || true)
      case "$t" in */virtual/*) t=virtual ;; esac
      printf 'L|%s|%s\n' "${n##*/}" "$t"
      if [ -L "$n/master" ]; then
        t=$(readlink "$n/master" 2>/dev/null || true)
        printf 'M|%s|%s\n' "${n##*/}" "${t##*/}"
      fi
    done
  fi
  for n in /sys/class/net/*; do
    [ -d "$n" ] || continue
    rd idx "$n/ifindex"
    rd op "$n/operstate"
    rd mt "$n/mtu"
    rd ma "$n/address"
    rd sp "$n/speed"
    rd dp "$n/duplex"
    rd ty "$n/type"
    dt=""
    if [ -r "$n/uevent" ]; then
      while IFS='=' read -r k v; do
        [ "$k" = "DEVTYPE" ] && dt="$v"
      done < "$n/uevent" 2>/dev/null
    fi
    [ -z "$dt" ] && [ -e "$n/tun_flags" ] && dt="tun"
    drv=""
    pci=""
    if [ -r "$n/device/uevent" ]; then
      while IFS='=' read -r k v; do
        case "$k" in
          DRIVER) drv="$v" ;;
          PCI_ID) pci="$v" ;;
        esac
      done < "$n/device/uevent" 2>/dev/null
    fi
    wl=0
    if [ -d "$n/wireless" ] || [ -d "$n/phy80211" ]; then
      wl=1
    fi
    printf 'I|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s\n' "${n##*/}" "$idx" "$op" "$mt" "$ma" "$sp" "$dp" "$ty" "$dt" "$drv" "$pci" "$wl"
  done

  if [ -n "$HAS_IP" ]; then
    sec "net.addrs"
    if [ -n "$HAS_AWK" ]; then
      $HAS_IP -o addr show 2>/dev/null | awk '{print $2 "|" $3 "|" $4}' || true
    else
      $HAS_IP -o addr show 2>/dev/null | sed -n 's/^[0-9]*:[[:space:]]*\([^[:space:]]*\)[[:space:]]*\(inet6\{0,1\}\)[[:space:]]\{1,\}\([^[:space:]]*\).*/\1|\2|\3/p' || true
    fi
  fi

  if [ -n "$HAS_VNSTAT" ]; then
    sec "net.vnstat"
    lim $HAS_VNSTAT --json 2>/dev/null || true
  fi

  if [ -n "$HAS_ZFS" ]; then
    if [ "$ZFS_JSON" -eq 1 ]; then
      sec "zfs.datasets.json"
      lim $HAS_ZFS list -j --json-int -o name,type,used,avail,refer,usedbysnapshots,compression,compressratio,quota,recordsize,mountpoint,encryption,keystatus 2>/dev/null || true
    else
      sec "zfs.datasets.text"
      lim $HAS_ZFS list -Hp -o name,type,used,avail,refer,usedbysnapshots,compression,compressratio,quota,recordsize,mountpoint,encryption,keystatus 2>/dev/null || true
    fi
  fi

  if [ -n "$HAS_DOCKER" ]; then
    if [ -r /var/run/docker.sock ]; then
      sec "containers.docker"
      lim $HAS_DOCKER ps -a --format '{"ID":{{json .ID}},"Names":{{json .Names}},"Image":{{json .Image}},"State":{{json .State}},"Status":{{json .Status}}}' 2>/dev/null || true
      sec "docker.networks"
      lim $HAS_DOCKER network ls --no-trunc --format '{"ID":{{json .ID}},"Name":{{json .Name}}}' 2>/dev/null || true
    else
      err "containers.docker" "needs_group:docker"
    fi
  elif [ -n "$HAS_PODMAN" ]; then
    sec "containers.podman"
    lim $HAS_PODMAN ps -a --format json 2>/dev/null || true
  fi
}

if [ "$ONCE" = "1" ]; then
  stamp
  emit_core
  emit_sensors
  emit_slow
  emit_inv
  emit_fs
  fin
  exit 0
fi

stamp
emit_core
fin
stamp
emit_hwmeta
emit_sensors
fin
last_sens="${ts%%.*}"
stamp
emit_slow
fin
stamp
emit_inv
fin
set -- /sys/class/net/*
inv_sig="$*"
stamp
emit_core
fin
sleep 0.5 2>/dev/null || sleep 1

nap() {
  ms="$INTERVAL_MS"
  case "$ts" in
    *.*)
      end=$(date +%s%3N 2>/dev/null || printf '')
      case "$end" in
        ''|*[!0-9]*) ;;
        *)
          el=$((end - ${ts%%.*}${ts##*.}))
          if [ "$AUTO" -eq 1 ]; then
            INTERVAL_MS=$((el * 10))
            [ "$INTERVAL_MS" -lt 200 ] && INTERVAL_MS=200
            [ "$INTERVAL_MS" -gt 2000 ] && INTERVAL_MS=2000
          fi
          ms=$((INTERVAL_MS - el))
          [ "$ms" -lt 20 ] && ms=20
          ;;
      esac
      ;;
  esac
  sleep "$((ms / 1000)).$(printf '%03d' $((ms % 1000)))" 2>/dev/null || sleep "$(((ms + 999) / 1000))"
}

first=1
last_slow="$last_sens"
last_inv="$last_sens"
while :; do
  stamp
  emit_core
  now="${ts%%.*}"
  if [ $((now - last_sens)) -ge "$SENS_SECS" ]; then
    emit_sensors
    last_sens="$now"
  fi
  slow_now=0
  if [ $((now - last_slow)) -ge "$SLOW_SECS" ]; then
    slow_now=1
    last_slow="$now"
    emit_slow
  fi
  set -- /sys/class/net/*
  cur_sig="$*"
  if [ $((now - last_inv)) -ge "$INV_SECS" ] || [ "$cur_sig" != "$inv_sig" ]; then
    inv_sig="$cur_sig"
    last_inv="$now"
    emit_inv
  fi
  [ "$slow_now" -eq 1 ] && emit_fs
  fin
  if [ "$first" -eq 1 ]; then
    first=0
    stamp
    emit_fs
    fin
  fi
  nap
done
