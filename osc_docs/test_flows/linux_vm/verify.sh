#!/bin/sh
# Hanya VM tanpa jaringan yang melakukan reboot. Jalankan dari root proyek.
set -eu
umask 077
folder=$(mktemp -d)
trap 'rm -f "$folder/osc-agent" "$folder/guest.py" "$folder/native_agent_linux.py" "$folder/run.sh" "$folder/result.log" "$folder/old.zip" "$folder/new.zip"; rmdir "$folder"' EXIT
here=$(dirname "$0")
cp "$here/guest.py" "$here/run.sh" "$here/../native_agent_linux.py" "$folder/"
marker='PASS A3 REBOOT'
case "${1:-}" in
  --packages)
    packages="$here/../../../osc_site/installers"
    cp "$packages/NorthAxisAgent-A3.5-Setup-Linux-x64.zip" "$folder/old.zip"
    cp "$packages/NorthAxisAgent-A3.6-Setup-Linux-x64.zip" "$folder/new.zip"
    cp "$here/packages_guest.py" "$folder/guest.py"
    marker='PASS A3.7 LINUX'
    ;;
  "") (cd "$here/../../../osc_auto" && CGO_ENABLED=0 GOOS=linux GOARCH=amd64 go build -trimpath -buildvcs=false -ldflags="-s -w" -o "$folder/osc-agent" ./cmd/omnisight-agent) ;;
  *) exit 2 ;;
esac
docker build -t nax-agent-vm:qa "$here"
set --
if test -w /dev/kvm; then set -- --device /dev/kvm; fi
status=0
docker run --rm --network none "$@" --memory 1600m --cpus 2 --security-opt no-new-privileges \
    --volume "$folder:/input:ro" nax-agent-vm:qa sh /input/run.sh >"$folder/result.log" 2>&1 || status=$?
cat "$folder/result.log"
test "$status" = 0 && grep -Fq "$marker" "$folder/result.log"
