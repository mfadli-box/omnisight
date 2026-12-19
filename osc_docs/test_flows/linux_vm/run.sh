#!/bin/sh
# Jalankan di kontainer uji QEMU tanpa jaringan. Hanya disk baru ini yang dipakai guest.
set -eu
test -d /guest/boot
test ! -e /guest-disk.raw
if test -f /input/new.zip; then
    cp /input/old.zip /input/new.zip /guest/root/
else
    cp /input/osc-agent /guest/root/osc-agent
fi
cp /input/guest.py /input/native_agent_linux.py /guest/root/
ln -s /dev/null /guest/etc/systemd/system/serial-getty@ttyS0.service
cat >/guest/etc/systemd/system/verify-agent.service <<'UNIT'
[Unit]
Description=Verifikasi agen setelah boot
After=osc-agent.service
FailureAction=poweroff

[Service]
Type=oneshot
WorkingDirectory=/root
ExecStart=/usr/bin/python3 -u /root/guest.py
StandardOutput=tty
StandardError=tty
TTYPath=/dev/ttyS0
TimeoutStartSec=140

[Install]
WantedBy=multi-user.target
UNIT
ln -s ../verify-agent.service /guest/etc/systemd/system/multi-user.target.wants/verify-agent.service
truncate -s 2G /guest-disk.raw
mkfs.ext4 -q -F -d /guest /guest-disk.raw
accel=tcg
cpu=max
if test -w /dev/kvm; then accel=kvm; cpu=host; fi
exec timeout 360 qemu-system-x86_64 -accel "$accel" -cpu "$cpu" -m 768 -smp 2 -nic none -display none -monitor none -serial stdio \
    -drive file=/guest-disk.raw,format=raw,if=virtio -kernel /guest/boot/vmlinuz -initrd /guest/boot/initrd.img \
    -append 'root=/dev/vda rw console=ttyS0 quiet systemd.show_status=false nax.test_vm=1'
