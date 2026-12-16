#!/bin/sh
set -eu
export DISPLAY=:99
export HOME=/tmp
Xvfb "$DISPLAY" -screen 0 1280x800x24 -nolisten tcp >/dev/null 2>&1 &
xvfb_pid=$!
while [ ! -S /tmp/.X11-unix/X99 ]; do
    kill -0 "$xvfb_pid"
    sleep 0.1
done
x11vnc -display "$DISPLAY" -localhost -no6 -nopw -forever -rfbport 5900 -reopen -quiet >/dev/null 2>&1 &
exec /pam-workspace
