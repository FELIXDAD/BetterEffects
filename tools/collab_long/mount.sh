#!/bin/bash
set -euo pipefail
for n in 0 1; do
    sudo mount -t cifs //127.0.0.1/film "$SMB_MOUNTS/$n" -o "credentials=$RUNNER_TEMP/smb-private/auth,port=$1,nosharesock,noserverino,cache=none,actimeo=0,vers=3.1.1,uid=$(id -u),gid=$(id -g),soft"
    findmnt -no FSTYPE,TARGET "$SMB_MOUNTS/$n" >&2
done
