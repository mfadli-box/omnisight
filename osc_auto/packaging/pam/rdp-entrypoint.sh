#!/bin/sh
set -eu
export HOME=/tmp
/opt/guacamole/sbin/guacd -b 127.0.0.1 -l 4822 -f >/dev/null 2>&1 &
exec /pam-workspace
