set -eu -o pipefail
mount_dir=$RUNNER_TEMP/loop-cifs
share=$RUNNER_TEMP/served
mkdir -p "$share" "$mount_dir"
chmod 777 "$share"
sudo systemctl stop smbd nmbd || true
# Loopback on an ephemeral VM only.
sudo tee "$RUNNER_TEMP/loop.conf" >/dev/null <<EOF
[global]
interfaces = lo
bind interfaces only = yes
smb ports = 445
map to guest = Bad User
disable netbios = yes
[bench]
path = $share
read only = no
guest ok = yes
force user = $(id -un)
EOF
sudo smbd -D -s "$RUNNER_TEMP/loop.conf"
sleep 1
sudo mount -t cifs //127.0.0.1/bench "$mount_dir" -o guest,vers=3.0,uid=$(id -u),gid=$(id -g),cache=none
trap 'sudo umount "$mount_dir"' EXIT
findmnt --target "$mount_dir" -no FSTYPE
CASE=network FIXTURE="$mount_dir/big.bae" strace -ff -yy -e trace=write,pwrite64,writev -o "$RUNNER_TEMP/io.trace" target/release/bae
python3 - "$RUNNER_TEMP/io.trace" <<'PY'
from collections import Counter
import sys,re
import glob
v=[int(m[1]) for path in glob.glob(sys.argv[1]+'.*') for line in open(path) if '/big.bae>' in line and (m:=re.search(r'= (\d+)$',line))]
print('writes',len(v),'total',sum(v),'sizes',Counter(v).most_common(25))
print('data writes',sum(x>=1<<20 for x in v));assert sum(v)>=80<<20
PY
