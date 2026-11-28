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

HAS_ZPOOL=$(command -v zpool 2>/dev/null || true)
HAS_ZFS=$(command -v zfs 2>/dev/null || true)
[ -e /dev/zfs ] || { HAS_ZPOOL=""; HAS_ZFS=""; }
HAS_IOSTAT=$(command -v iostat 2>/dev/null || true)
HAS_SWAPINFO=$(command -v swapinfo 2>/dev/null || true)
HAS_VNSTAT=$(command -v vnstat 2>/dev/null || true)
HAS_DOCKER=$(command -v docker 2>/dev/null || true)
HAS_PODMAN=$(command -v podman 2>/dev/null || true)
HAS_JLS=$(command -v jls 2>/dev/null || true)
TMO=$(command -v timeout 2>/dev/null || true)
ZFS_JSON=""
SUBSEC=0
case "$(date +%s.%N 2>/dev/null)" in
  *.[0-9][0-9][0-9]*) SUBSEC=1 ;;
esac

sec() { printf '@@sec %s\n' "$1"; }
err() { printf '@@err %s %s\n' "$1" "$2"; }
nomark() { sed 's/^[^[:alnum:]/]/ &/'; }
lim() {
  if [ -n "$TMO" ]; then
    "$TMO" 5 "$@"
  else
    "$@"
  fi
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
  if [ "$SUBSEC" -eq 1 ]; then
    ts=$(date +%s.%N 2>/dev/null)
    ts="${ts%??????}"
  else
    ts=$(date +%s 2>/dev/null || printf '0')
  fi
  printf '@@frame %s\n' "$ts"
}
fin() { printf '@@end\n'; }

emit_core() {
  {
    sysctl -i kern.cp_time kern.cp_times kern.boottime vm.loadavg vm.stats.sys.v_swtch vm.stats.sys.v_intr hw.physmem hw.pagesize \
      vm.stats.vm.v_free_count vm.stats.vm.v_inactive_count vm.stats.vm.v_laundry_count vm.stats.vm.v_active_count vm.stats.vm.v_wire_count \
      vfs.bufspace vm.stats.vm.v_swappgsin vm.stats.vm.v_swappgsout kern.openfiles kern.maxfiles \
      kstat.zfs.misc.arcstats.size kstat.zfs.misc.arcstats.c kstat.zfs.misc.arcstats.c_min kstat.zfs.misc.arcstats.c_max \
      kstat.zfs.misc.arcstats.hits kstat.zfs.misc.arcstats.misses kstat.zfs.misc.arcstats.mru_size kstat.zfs.misc.arcstats.mfu_size \
      kstat.zfs.misc.arcstats.l2_size kstat.zfs.misc.arcstats.l2_hits kstat.zfs.misc.arcstats.l2_misses vm.vmtotal
    if [ -n "$HAS_SWAPINFO" ]; then
      printf '@@swap\n'
      swapinfo -k
    fi
    printf '@@if\n'
    netstat -ibnd
    printf '@@tcp\n'
    netstat -s -p tcp
    printf '@@udp\n'
    netstat -s -p udp
    if [ -n "$HAS_IOSTAT" ]; then
      printf '@@io\n'
      iostat -x -I
    fi
  } 2>/dev/null </dev/null | awk -v now="$ts" '
    function n(v) { return (v ~ /^[0-9]+$/) ? v : 0 }
    /^@@[a-z]+$/ { part = substr($0, 3); next }
    part == "" {
      if ($0 ~ /^[a-z][a-z0-9_.]*: /) {
        k = $1
        sub(/:$/, "", k)
        v[k] = $0
        sub(/^[^:]*: /, "", v[k])
      } else if ($0 ~ /^Processes:/) {
        s = $0
        gsub(/[^0-9 ]/, " ", s)
        np = split(s, pp, " ")
        runq = pp[1]
        for (i = 1; i <= np; i++) tasks += pp[i]
      }
      next
    }
    part == "swap" {
      if ($1 != "Device" && $1 != "Total" && $2 ~ /^[0-9]+$/) { swt += $2; swu += $3 }
      next
    }
    part == "if" {
      if ($3 ~ /^<Link#/) {
        nm = $1
        sub(/\*$/, "", nm)
        if (!(nm in seen)) {
          seen[nm] = 1
          ifs[++nif] = sprintf("%s: %s %s %s %s 0 0 0 0 %s %s %s %s 0 %s 0 0", nm, n($(NF-5)), n($(NF-8)), n($(NF-7)), n($(NF-6)), n($(NF-2)), n($(NF-4)), n($(NF-3)), n($NF), n($(NF-1)))
        }
      }
      next
    }
    part == "tcp" {
      x = $1
      if (x !~ /^[0-9]+$/) next
      if ($0 ~ / packets sent$/ && !osg) osg = x
      else if ($0 ~ /data packets \(.*\) retransmitted$/ && !rtx) rtx = x
      else if ($0 ~ / connection requests$/) aop = x
      else if ($0 ~ / connection accepts$/) pop = x
      else if ($0 ~ / bad connection attempts$/) bad = x
      else if ($0 ~ / listen queue overflows$/) lqo = x
      else if ($0 ~ / embryonic connections? dropped$/) emb = x
      else if ($0 ~ / connections closed \(including [0-9]+ drops?\)$/) { s = $0; sub(/.*including /, "", s); drp = s + 0 }
      else if ($0 ~ / retransmit timeouts?$/) rto = x
      else if ($0 ~ / discarded for bad checksums?$/) csum = x
      else if ($0 ~ / discarded for bad header offset fields?$/) ierr += x
      else if ($0 ~ / discarded because packet too short$/) ierr += x
      else if ($0 ~ / connections? in [A-Z_0-9]+ state$/) { st = $(NF-1); stc[st] = x }
      next
    }
    part == "udp" {
      x = $1
      if (x !~ /^[0-9]+$/) next
      if ($0 ~ / with incomplete header$/ || $0 ~ / with bad data length field$/ || $0 ~ / with bad checksum$/) uerr += x
      else if ($0 ~ / dropped due to full socket buffers$/) { urcv = x; uerr += x }
      next
    }
    part == "io" {
      if ($1 == "device" || $1 ~ /^(cd|pass)[0-9]/ || NF < 8) next
      dio[++ndio] = sprintf("0 0 %s %d 0 %d 0 %d 0 %d 0 0 %d 0", $1, $2, $4 * 2, $3, $5 * 2, $8 * 1000)
      next
    }
    END {
      split(v["kern.cp_time"], c, " ")
      print "@@sec cpu.stat"
      printf "cpu %d %d %d %d 0 %d 0 0\n", c[1], c[2], c[3], c[5], c[4]
      m = split(v["kern.cp_times"], ct, " ")
      for (i = 0; i * 5 + 5 <= m; i++) printf "cpu%d %d %d %d %d 0 %d 0 0\n", i, ct[i*5+1], ct[i*5+2], ct[i*5+3], ct[i*5+5], ct[i*5+4]
      bt = v["kern.boottime"]
      bs = bt; sub(/^[^=]*= /, "", bs); sub(/,.*/, "", bs)
      bu = bt; sub(/.*usec = /, "", bu); sub(/ .*/, "", bu)
      printf "ctxt %d\nbtime %d\nintr %d\n", v["vm.stats.sys.v_swtch"], bs, v["vm.stats.sys.v_intr"]
      la = v["vm.loadavg"]
      gsub(/[{}]/, "", la)
      split(la, l, " ")
      print "@@sec load"
      printf "%s %s %s %d/%d 0\n", l[1], l[2], l[3], runq, tasks
      if (bs > 0 && now > 0) {
        print "@@sec uptime"
        printf "%.2f 0.00\n", now - bs - bu / 1000000
      }
      pg = v["hw.pagesize"] / 1024
      if (pg <= 0) pg = 4
      fr = v["vm.stats.vm.v_free_count"] * pg
      ina = v["vm.stats.vm.v_inactive_count"] * pg
      lau = v["vm.stats.vm.v_laundry_count"] * pg
      buf = int(v["vfs.bufspace"] / 1024)
      print "@@sec mem.info"
      printf "MemTotal: %d kB\nMemFree: %d kB\nMemAvailable: %d kB\nBuffers: %d kB\nCached: %d kB\n", v["hw.physmem"] / 1024, fr, fr + ina, buf, ina
      printf "Active: %d kB\nInactive: %d kB\nLaundry: %d kB\nWired: %d kB\n", v["vm.stats.vm.v_active_count"] * pg, ina, lau, v["vm.stats.vm.v_wire_count"] * pg
      printf "SwapTotal: %d kB\nSwapFree: %d kB\n", swt, swt - swu
      print "@@sec vmstat"
      printf "pswpin %d\npswpout %d\n", v["vm.stats.vm.v_swappgsin"], v["vm.stats.vm.v_swappgsout"]
      if ("kern.openfiles" in v) {
        print "@@sec file.nr"
        printf "%d 0 %d\n", v["kern.openfiles"], v["kern.maxfiles"]
      }
      if (nif > 0) {
        print "@@sec net.dev"
        for (i = 1; i <= nif; i++) print ifs[i]
      }
      if (osg != "") {
        print "@@sec net.snmp"
        print "Tcp: ActiveOpens PassiveOpens AttemptFails EstabResets CurrEstab InErrs OutSegs RetransSegs InCsumErrors OutRsts"
        printf "Tcp: %d %d %d %d %d %d %d %d %d 0\n", aop, pop, bad + emb, drp, stc["ESTABLISHED"] + stc["CLOSE_WAIT"], ierr + csum, osg, rtx, csum
        print "Udp: InErrors RcvbufErrors SndbufErrors"
        printf "Udp: %d %d 0\n", uerr, urcv
        print "@@sec net.netstat"
        print "TcpExt: ListenOverflows ListenDrops TCPTimeouts TCPSynRetrans"
        printf "TcpExt: %d %d %d 0\n", lqo, lqo, rto
      }
      if (length(stc) > 0) {
        print "@@sec tcp.states"
        split("ESTABLISHED:01 SYN_SENT:02 SYN_RECEIVED:03 FIN_WAIT_1:04 FIN_WAIT_2:05 TIME_WAIT:06 CLOSED:07 CLOSE_WAIT:08 LAST_ACK:09 LISTEN:0A CLOSING:0B", sm, " ")
        for (i in sm) {
          split(sm[i], kv, ":")
          if (stc[kv[1]] > 0) printf "%s %d\n", kv[2], stc[kv[1]]
        }
      }
      if (ndio > 0) {
        print "@@sec disk.stats"
        for (i = 1; i <= ndio; i++) print dio[i]
      }
      if ("kstat.zfs.misc.arcstats.size" in v) {
        print "@@sec zfs.arc"
        split("size c c_min c_max hits misses mru_size mfu_size l2_size l2_hits l2_misses", an, " ")
        for (i = 1; i <= 11; i++) if (("kstat.zfs.misc.arcstats." an[i]) in v) printf "%s 4 %s\n", an[i], v["kstat.zfs.misc.arcstats." an[i]]
      }
    }'
}

emit_sensors() {
  sysctl -i dev.cpu hw.acpi.thermal 2>/dev/null </dev/null | awk '
    $1 ~ /^dev\.cpu\.[0-9]+\.temperature:$/ {
      split($1, p, ".")
      t = $2; sub(/C$/, "", t)
      ct[p[3]] = t
      next
    }
    $1 ~ /^dev\.cpu\.[0-9]+\.coretemp\.tjmax:$/ {
      split($1, p, ".")
      t = $2; sub(/C$/, "", t)
      tj[p[3]] = t
      next
    }
    $1 ~ /^dev\.cpu\.0\.%driver:$/ { next }
    $1 ~ /^hw\.acpi\.thermal\.tz[0-9]+\.temperature:$/ {
      split($1, p, ".")
      t = $2; sub(/C$/, "", t)
      tz[p[4]] = t
      next
    }
    END {
      if (length(ct) > 0) {
        print "@@sec hwmon"
        print "/sys/class/hwmon/hwmon0/name=" (length(tj) > 0 ? "coretemp" : "cputemp")
        for (i in ct) {
          printf "/sys/class/hwmon/hwmon0/temp%d_label=Core %d\n", i + 1, i
          printf "/sys/class/hwmon/hwmon0/temp%d_input=%d\n", i + 1, ct[i] * 1000
          if (i in tj) printf "/sys/class/hwmon/hwmon0/temp%d_crit=%d\n", i + 1, tj[i] * 1000
        }
      }
      if (length(tz) > 0) {
        print "@@sec thermal"
        for (z in tz) {
          printf "/sys/class/thermal/thermal_zone%s/type=acpi%s\n", substr(z, 3), z
          printf "/sys/class/thermal/thermal_zone%s/temp=%d\n", substr(z, 3), tz[z] * 1000
        }
      }
    }'
}

emit_slow() {
  zfs_mode
  sec "cpu.freq"
  sysctl -i dev.cpu 2>/dev/null </dev/null | awk '$1 ~ /^dev\.cpu\.[0-9]+\.freq:$/ { split($1, p, "."); printf "/sys/devices/system/cpu/cpu%d/cpufreq/scaling_cur_freq=%d\n", p[3], $2 * 1000 }'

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
    sec "zfs.objset"
    for zp in $($HAS_ZPOOL list -Ho name 2>/dev/null </dev/null); do
      sysctl -i "kstat.zfs.$zp.dataset" 2>/dev/null </dev/null
    done | awk '
      $1 ~ /\.dataset\.objset-0x[0-9a-f]+\.(dataset_name|reads|writes|nread|nwritten):$/ {
        k = $1; sub(/:$/, "", k)
        np = split(k, p, ".")
        id = p[3] "/" p[np - 1]
        if (id != last) { print "FILE:/proc/spl/kstat/zfs/" p[3] "/" p[np - 1]; last = id }
        val = $0; sub(/^[^:]*: /, "", val)
        printf "%s 4 %s\n", p[np], val
      }'
  fi

  sec "system.meta"
  rk=$(sysctl -n kern.osrelease 2>/dev/null || true)
  ik=$(freebsd-version -k 2>/dev/null || true)
  if [ -n "$ik" ] && [ -n "$rk" ] && [ "$ik" != "$rk" ]; then
    printf 'reboot_required=1\n'
  else
    printf 'reboot_required=0\n'
  fi
  who 2>/dev/null | sed 's/^/who=/' || true
}

IFC=1
ifconfig -l >/dev/null 2>&1 || IFC=0
ifnames() {
  if [ "$IFC" -eq 1 ]; then
    ifconfig -l 2>/dev/null || true
  else
    netstat -inW 2>/dev/null | awk '$3 ~ /^<Link/ { n = $1; sub(/\*$/, "", n); printf "%s ", n }' || true
  fi
}
ifall() {
  if [ "$IFC" -eq 1 ]; then
    ifconfig -a 2>/dev/null || true
    return 0
  fi
  netstat -inW 2>/dev/null | awk '
    NR == 1 { next }
    $3 ~ /^<Link/ {
      n = $1
      up = (n !~ /\*$/)
      sub(/\*$/, "", n)
      printf "%s: flags=1<%s> mtu %s\n", n, (up ? "UP,RUNNING" : "DOWN"), $2
      if ($4 ~ /^[0-9a-fA-F][0-9a-fA-F]:/) printf "\tether %s\n", $4
      next
    }
    $3 ~ /\// {
      pl = $3
      sub(/.*\//, "", pl)
      a = $4
      if (a ~ /:/) {
        sub(/%.*/, "", a)
        printf "\tinet6 %s prefixlen %d\n", a, pl
      } else {
        m = ""
        for (i = 0; i < 8; i++) {
          b = pl - 4 * i
          if (b > 4) b = 4
          if (b < 0) b = 0
          m = m substr("08cef", b + 1, 1)
        }
        printf "\tinet %s netmask 0x%s\n", a, m
      }
    }' || true
}

emit_fs() {
  sec "fs.df"
  lim df -kP 2>/dev/null | nomark || true
  sec "fs.dfi"
  lim df -iP 2>/dev/null | awk 'NR == 1 { print; next } NF >= 9 { print $1, $6 + $7, $6, $7, $8, $9 }' | nomark || true
  sec "fs.mounts"
  {
    mount -p 2>/dev/null || lim df -kT 2>/dev/null | awk 'NR > 1 && NF >= 7 { print $1, $7, $2, "rw" }'
  } | awk '$3 !~ /^(devfs|fdescfs|procfs|linprocfs|linsysfs|tmpfs|nullfs|autofs)$/ { print $1, $2, $3, $4 }' | nomark || true
}

emit_inv() {
  zfs_mode
  if command -v geom >/dev/null 2>&1; then
    sec "blk.info"
    geom disk list 2>/dev/null </dev/null | awk '
      function out() { if (nm != "" && nm !~ /^cd[0-9]/) printf "%s|%d|%d|%s\n", nm, sz / 512, rot, md; nm = ""; sz = 0; rot = 0; md = "" }
      /^Geom name:/ { out(); nm = $3 }
      /^ *Mediasize:/ { sz = $2 }
      /^ *rotationrate:/ { rot = ($2 ~ /^[0-9]+$/ && $2 > 1) ? 1 : 0 }
      /^ *descr:/ { md = $0; sub(/^ *descr: */, "", md); if (md == "(null)") md = "" }
      END { out() }' || true
  fi

  ifl=$(ifnames)
  sec "net.inv"
  {
    ifall
    printf '@@sys\n'
    for i in $ifl; do
      d=${i%%[0-9]*}
      u=${i#"$d"}
      case "$u" in ''|*[!0-9]*) continue ;; esac
      p=$(sysctl -n "dev.$d.$u.%parent" 2>/dev/null || true)
      [ -n "$p" ] || continue
      pn=$(sysctl -n "dev.$d.$u.%pnpinfo" 2>/dev/null || true)
      case "$pn" in
        *vendor=*) ;;
        *) pd=${p%%[0-9]*}; pn=$(sysctl -n "dev.$pd.${p#"$pd"}.%pnpinfo" 2>/dev/null || true) ;;
      esac
      printf '%s %s %s %s\n' "$i" "$d" "$p" "$pn"
    done
  } </dev/null | awk '
    function flush() {
      if (nm == "") return
      kind = ""
      if (nm ~ /^bridge/) kind = "bridge"
      else if (nm ~ /^lagg/) kind = "bond"
      else if (nm ~ /^epair/) kind = "veth"
      else if (nm ~ /^(tun|tap)/) kind = "tun"
      else if (nm ~ /^wg/) kind = "wireguard"
      else if (nm ~ /^(gif|stf)/) kind = "ipip"
      else if (nm ~ /^gre/) kind = "gre"
      else if (nm ~ /^vxlan/) kind = "vxlan"
      else if (nm ~ /^vlan/ || nm ~ /\./) kind = "vlan"
      ty = (nm ~ /^lo[0-9]/) ? 772 : ((mac != "") ? 1 : 0)
      ni++
      on[ni] = nm; ost[ni] = st; omtu[ni] = mtu; omac[ni] = mac; ospd[ni] = spd; odup[ni] = dup; oty[ni] = ty; okind[ni] = kind; owl[ni] = wl
      nm = ""
    }
    /^@@sys$/ { flush(); part = "sys"; next }
    part == "sys" {
      dev[$1] = $3; drv[$1] = $2
      if ($0 ~ /vendor=0x[0-9a-fA-F]+/ && $0 ~ /device=0x[0-9a-fA-F]+/) {
        v = $0; sub(/.*vendor=0x/, "", v); sub(/ .*/, "", v)
        d = $0; sub(/.*device=0x/, "", d); sub(/ .*/, "", d)
        pci[$1] = tolower(v) ":" tolower(d)
      }
      next
    }
    /^[^ \t]/ {
      flush()
      nm = $1; sub(/:$/, "", nm)
      mtu = ""; for (i = 2; i < NF; i++) if ($i == "mtu") mtu = $(i + 1)
      st = ($0 ~ /[<,]UP[,>]/ && $0 ~ /RUNNING/) ? "up" : "down"
      mac = ""; spd = ""; dup = ""; wl = 0
      next
    }
    /^[ \t]+ether / { mac = $2; next }
    /^[ \t]+status: / { if ($2 == "no") st = "down"; next }
    /^[ \t]+media: / {
      if ($0 ~ /IEEE 802\.11/) wl = 1
      if (match($0, /[0-9]+G?base/)) {
        s = substr($0, RSTART, RLENGTH - 4)
        spd = (s ~ /G$/) ? (s + 0) * 1000 : s + 0
      }
      if ($0 ~ /full-duplex/) dup = "full"; else if ($0 ~ /half-duplex/) dup = "half"
      next
    }
    /^[ \t]+member: / { mem[$2] = nm; next }
    /^[ \t]+laggport: / { mem[$2] = nm; next }
    END {
      flush()
      for (i = 1; i <= ni; i++) {
        n = on[i]
        if (n in dev) {
          path = (dev[n] ~ /^virtio/) ? "/devices/virtio/" dev[n] "/" n : "/devices/pci/" dev[n] "/" n
          print "L|" n "|" path
        }
        if (n in mem) print "M|" n "|" mem[n]
        printf "I|%s|%d|%s|%s|%s|%s|%s|%s|%s|%s|%s|%s\n", n, i, ost[i], omtu[i], omac[i], ospd[i], odup[i], oty[i], okind[i], drv[n], pci[n], owl[i]
      }
    }' || true

  sec "net.addrs"
  ifall </dev/null | awk '
    /^[^ \t]/ { nm = $1; sub(/:$/, "", nm); next }
    $1 == "inet" {
      pl = 0
      for (i = 3; i < NF; i++) if ($i == "netmask") { h = $(i + 1); sub(/^0x/, "", h); for (j = 1; j <= length(h); j++) { c = index("0123456789abcdef", tolower(substr(h, j, 1))) - 1; while (c > 0) { pl += c % 2; c = int(c / 2) } } }
      print nm "|inet|" $2 "/" pl
      next
    }
    $1 == "inet6" {
      a = $2; sub(/%.*/, "", a)
      pl = 128
      for (i = 3; i < NF; i++) if ($i == "prefixlen") pl = $(i + 1)
      print nm "|inet6|" a "/" pl
    }' || true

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

  jl=""
  [ -n "$HAS_JLS" ] && jl=$(jls -q jid name path 2>/dev/null </dev/null || true)
  if [ -n "$jl" ]; then
    sec "containers.docker"
    printf '%s\n' "$jl" | awk '
      function q(s) { gsub(/\\/, "\\\\", s); gsub(/"/, "\\\"", s); return "\"" s "\"" }
      NF >= 2 { printf "{\"ID\":%s,\"Names\":%s,\"Image\":%s,\"State\":\"running\",\"Status\":%s}\n", q($1), q($2), q($3), q("jail " $1) }'
  elif [ -n "$HAS_DOCKER" ] && [ -r /var/run/docker.sock ]; then
    sec "containers.docker"
    lim $HAS_DOCKER ps -a --format '{"ID":{{json .ID}},"Names":{{json .Names}},"Image":{{json .Image}},"State":{{json .State}},"Status":{{json .Status}}}' 2>/dev/null || true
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
emit_sensors
fin
last_sens="${ts%%.*}"
stamp
emit_slow
fin
stamp
emit_inv
fin
inv_sig=$(ifnames)
stamp
emit_core
fin
sleep 0.5 2>/dev/null || sleep 1

nap() {
  ms="$INTERVAL_MS"
  if [ "$SUBSEC" -eq 1 ]; then
    end=$(date +%s.%N 2>/dev/null)
    end="${end%??????}"
    s0="${ts%%.*}"
    f0="${ts#*.}"
    s1="${end%%.*}"
    f1="${end#*.}"
    case "$s1$f1$s0$f0" in
      ''|*[!0-9]*) ;;
      *)
        el=$(( (s1 - s0) * 1000 + (1$f1 - 1$f0) ))
        if [ "$AUTO" -eq 1 ]; then
          INTERVAL_MS=$((el * 10))
          [ "$INTERVAL_MS" -lt 200 ] && INTERVAL_MS=200
          [ "$INTERVAL_MS" -gt 2000 ] && INTERVAL_MS=2000
        fi
        ms=$((INTERVAL_MS - el))
        [ "$ms" -lt 20 ] && ms=20
        ;;
    esac
  fi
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
  cur_sig=$(ifnames)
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
