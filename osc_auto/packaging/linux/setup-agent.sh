#!/bin/bash
set -euo pipefail
umask 077
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
dir=/etc/omnisight
binary=/usr/local/bin/osc-agent
digest=ac1c0748ef522d17ee740128920f2e8cb9535f61e0da15661e1ec62cefa8787e
previous=a096b35107b93338e3a51a67943cc1d85c42105bb5c0305f33bda1317d45a360
fail() { echo "$1" >&2; exit 1; }
verify() { printf '%s  %s\n' "${2:-$digest}" "$1" | sha256sum --check --status || fail 'Biner tidak sesuai paket.'; }
endpoint() { [[ $1 =~ ^https://[a-zA-Z0-9.-]+(:[0-9]{1,5})?/api/v1/telemetry/ingest$ ]]; }
[[ $EUID == 0 && $(uname -m) == x86_64 && -d /run/systemd/system ]] || fail 'Memerlukan root dan systemd Linux x64.'
source_bin=$(dirname "$(realpath "$0")")/osc-agent
case ${1:-} in
install)
  [[ $# == 4 || $# == 5 ]] || fail 'install ID KEY_FILE ENDPOINT [BACKUP]'
  [[ $2 =~ ^[a-zA-Z0-9_-]{1,128}$ ]] || fail 'ID tidak valid.'
  endpoint "$4" || fail 'Endpoint utama tidak valid.'
  if [[ $# == 5 ]]; then endpoint "$5" && [[ $4 != "$5" ]] || fail 'Endpoint cadangan tidak valid.'; fi
  [[ -f $3 && $(cat -- "$3") =~ ^[a-f0-9]{64}$ ]] || fail 'Berkas kunci tidak valid.'
  for path in "$dir" "$binary" /etc/systemd/system/osc-agent.service /var/lib/osc-agent; do
    [[ ! -e $path && ! -L $path ]] || fail "Periksa instalasi lama di $path."
  done
  verify "$source_bin"
  marker=$(cat /proc/sys/kernel/random/uuid)
  mkdir -m 700 "$dir"
  trap 'unlink "$dir/hmac_key" || true; unlink "$dir/agent.env" || true; rmdir "$dir" || true' EXIT
  install -m 600 -- "$3" "$dir/hmac_key"
  printf 'AGENT_ID=%s\nBACKEND_TELEMETRY_URL=%s\nBACKEND_TELEMETRY_BACKUP_URL=%s\nAGENT_DEPLOYMENT=install:%s\n' "$2" "$4" "${5:-}" "$marker" > "$dir/agent.env"
  "$source_bin" --install
  trap - EXIT
  "$binary" --start
  ;;
upgrade)
  [[ $# == 1 && ! -L $binary && ! -L $dir && ! -L $dir/agent.env ]] || fail 'Periksa instalasi.'
  verify "$binary" "$previous"
  verify "$source_bin"
  systemctl is-active --quiet osc-agent.service
  systemctl is-enabled --quiet osc-agent.service
  grep -Eq '^AGENT_DEPLOYMENT=(install:[0-9a-f-]{36}|upgrade:[0-9a-f-]{36}:A3[.]4)$' "$dir/agent.env" || fail 'Penanda instalasi A3.5 tidak ditemukan.'
  stage=$(mktemp -d /usr/local/bin/.osc-agent.XXXXXXXX)
  config=$(mktemp -d "$dir/.upgrade.XXXXXXXX")
  rollback=0
  finish() {
    if ((rollback)); then
      echo 'Memulihkan A3.5.' >&2
      systemctl stop osc-agent.service || return 1
      mv -f "$stage/old" "$binary" || return 1
      mv -f "$config/old" "$dir/agent.env" || return 1
      systemctl start osc-agent.service || return 1
    fi
    rm -f "$stage/old" "$stage/new" "$config/old" "$config/new"
    rmdir "$stage" "$config"
  }
  trap finish EXIT
  install -m 755 "$source_bin" "$stage/new"
  verify "$stage/new"
  cp -p "$binary" "$stage/old"
  cp -p "$dir/agent.env" "$config/old"
  marker=$(cat /proc/sys/kernel/random/uuid)
  sed "s/^AGENT_DEPLOYMENT=.*/AGENT_DEPLOYMENT=upgrade:$marker:A3.5/" "$config/old" > "$config/new"
  rollback=1
  systemctl stop osc-agent.service
  mv -f "$stage/new" "$binary"
  mv -f "$config/new" "$dir/agent.env"
  systemctl start osc-agent.service
  systemctl is-active --quiet osc-agent.service
  rollback=0
  echo 'Upgrade A3.6 selesai. Periksa status setelah pengiriman berikutnya.'
  ;;
status)
  verify "$binary"
  "$binary" --version
  "$binary" --status
  "$binary" healthcheck
  ;;
diagnose)
  verify "$binary"
  failed=0
  "$binary" --version
  systemctl is-enabled osc-agent.service || failed=1
  systemctl is-active osc-agent.service || failed=1
  "$binary" healthcheck || failed=1
  timedatectl show -p NTPSynchronized -p NTP || echo 'Status waktu tidak tersedia.' >&2
  urls=()
  while IFS= read -r line; do
    case "$line" in
      BACKEND_TELEMETRY_URL=*|BACKEND_TELEMETRY_BACKUP_URL=*) urls+=("$line");;
    esac
  done < "$dir/agent.env"
  env -i PATH="$PATH" "${urls[@]}" "$binary" --diagnose || failed=1
  exit "$failed"
  ;;
uninstall)
  verify "$binary"
  settings=()
  while IFS= read -r line; do
    case "$line" in
      AGENT_ID=*|BACKEND_TELEMETRY_URL=*|BACKEND_TELEMETRY_BACKUP_URL=*|AGENT_DEPLOYMENT=install:*|AGENT_DEPLOYMENT=upgrade:*) settings+=("$line");;
      *) fail 'Konfigurasi tidak sesuai paket.';;
    esac
  done < "$dir/agent.env"
  [[ ${#settings[@]} == 4 ]] || fail 'Konfigurasi tidak lengkap.'
  "$binary" --uninstall
  env -i PATH="$PATH" "${settings[@]}" AGENT_HMAC_KEY_FILE="$dir/hmac_key" "$binary" --report-uninstall || echo 'Riwayat penghapusan belum tercatat.' >&2
  unlink "$dir/hmac_key"
  unlink "$dir/agent.env"
  unlink "$binary"
  rmdir "$dir" || echo 'Direktori konfigurasi masih berisi berkas lain.'
  echo 'Kredensial server dan data antrean systemd tetap tersimpan.'
  ;;
*) fail 'Pilih install, upgrade, status, diagnose atau uninstall.';;
esac
