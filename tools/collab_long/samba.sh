#!/bin/bash
set -euo pipefail
export SMB_ROOT="$RUNNER_TEMP/smb-private/film" SMB_MOUNTS="$RUNNER_TEMP/mounts"
dir="$RUNNER_TEMP/smb-private"
if ! sudo modprobe cifs; then
    sudo apt-get install -y -qq "linux-modules-extra-$(uname -r)"
    sudo modprobe cifs
fi
umask 077
mkdir -p "$SMB_ROOT" "$SMB_MOUNTS"/{0,1}
cat > "$dir/smb.conf" <<END
[global]
interfaces = 127.0.0.1
bind interfaces only = yes
smb ports = 14455
server min protocol = SMB3
private dir = $dir
state directory = $dir
lock directory = $dir
cache directory = $dir
pid directory = $dir
log file = $dir/server.log
passdb backend = tdbsam:$dir/test.tdb
disable netbios = yes
load printers = no
printing = bsd
printcap name = /dev/null
[film]
path = $SMB_ROOT
read only = no
valid users = $(id -un)
END
password=$(openssl rand -hex 20)
printf 'username=%s\npassword=%s\n' "$(id -un)" "$password" > "$dir/auth"
printf '%s\n%s\n' "$password" "$password" | sudo smbpasswd -s -c "$dir/smb.conf" -a "$(id -un)"
sudo smbd -D -s "$dir/smb.conf"
echo "SMB_ROOT=$SMB_ROOT" >> "$GITHUB_ENV"
echo "SMB_MOUNTS=$SMB_MOUNTS" >> "$GITHUB_ENV"
sleep 1
bash tools/collab_long/mount.sh 14455
printf fixture > "$SMB_MOUNTS/0/preflight"
cmp "$SMB_MOUNTS/0/preflight" "$SMB_MOUNTS/1/preflight"
rm "$SMB_MOUNTS/1/preflight"
if [[ ${1:-} != lan ]]; then
    sudo umount "$SMB_MOUNTS/0" "$SMB_MOUNTS/1"
fi
