#!/bin/bash
# Read-only health probe for node_exporter on one box. Sent over SSM by the
# node-exporter watcher; the app prepends NE_VERSION and NE_FRESH_MINS.
#
# Healthy means ALL six checks pass. It changes nothing: no start, stop,
# enable or restart of anything, and no writes. It also never prints the
# crontab -- only whether an entry exists.
#
# Port 9100 is judged by who OWNS the listener (`ss -tlnp`), never by a
# request: the exporter sits behind a TLS web config, so a plain probe of
# the port fails on a healthy box.
#
# Every marker is assembled at run time so the echoed command line never
# contains one. A check prints exactly one of OK / FAIL; the last line is
# the done marker, and the app treats a missing marker as Unknown.
set -u

NE_VERSION="${NE_VERSION:-}"
NE_FRESH_MINS="${NE_FRESH_MINS:-15}"

report() {
  v=FAIL
  [ "$2" = pass ] && v=OK
  echo "__NE_${1}_${v}__"
}

# 1. binary present, executable, expected version (blank skips the version).
r=fail
if [ -x /usr/bin/node_exporter ]; then
  if [ -z "$NE_VERSION" ] || /usr/bin/node_exporter --version 2>&1 | grep -qF "version ${NE_VERSION} "; then
    r=pass
  fi
fi
report binary "$r"

# 2. service active and enabled.
r=fail
if [ "$(systemctl is-active node_exporter 2>/dev/null)" = active ] && [ "$(systemctl is-enabled node_exporter 2>/dev/null)" = enabled ]; then
  r=pass
fi
report service "$r"

# 3. unit file present.
r=fail
[ -e /usr/lib/systemd/system/node_exporter.service ] && r=pass
report unit "$r"

# 4. port 9100 listening, owned by node_exporter.
r=fail
if ss -tlnp 2>/dev/null | grep -E ':9100[[:space:]]' | grep -q node_exporter; then
  r=pass
fi
report port "$r"

# 5. at least one collector script, each with a root cron entry, plus the
# service monitor's entry. Comment lines in the crontab do not count.
r=pass
n=0
ct=$(crontab -l 2>/dev/null | grep -v '^[[:space:]]*#')
for f in /usr/local/sbin/*collector*.sh; do
  [ -e "$f" ] || continue
  n=$((n + 1))
  echo "$ct" | grep -qF "$f" || r=fail
done
[ "$n" -gt 0 ] || r=fail
echo "$ct" | grep -qF service_monitor.py || r=fail
report cron "$r"

# 6. a .prom file modified within the freshness window.
r=fail
if find /opt/node_exporter/metrics -maxdepth 1 -name '*.prom' -mmin "-${NE_FRESH_MINS}" 2>/dev/null | grep -q .; then
  r=pass
fi
report metrics "$r"

d=DONE
echo "__NE_${d}__"
