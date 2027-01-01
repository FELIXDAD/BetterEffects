set -u
LOCKFILE=/private/tmp/bae-locks/pointer.lockf
OWNER=/private/tmp/bae-locks/pointer.owner
WAIT=1800; IDLE=3; MAXHOLD=900
while [ $# -gt 0 ]; do
  case "$1" in
    --wait) WAIT=$2; shift 2 ;;
    --idle) IDLE=$2; shift 2 ;;
    --max-hold) MAXHOLD=$2; shift 2 ;;
    --) shift; break ;;
    *) echo "usage: pointer_lock.sh [--wait SEC] [--idle SEC] [--max-hold SEC] -- command [args...]" >&2; exit 2 ;;
  esac
done
[ $# -gt 0 ] || { echo "pointer_lock: no command given" >&2; exit 2; }
mkdir -p /private/tmp/bae-locks
export PL_IDLE=$IDLE PL_MAXHOLD=$MAXHOLD PL_OWNER=$OWNER PL_WHO="$(basename "$(pwd)")"
exec /usr/bin/lockf -k -t "$WAIT" "$LOCKFILE" /bin/bash -c '
  idle() { ioreg -c IOHIDSystem | awk "/HIDIdleTime/{print int(\$NF/1000000000); exit}"; }
  echo "$PL_WHO pid $$ since $(date "+%H:%M:%S")" > "$PL_OWNER"
  while [ "$(idle)" -lt "$PL_IDLE" ]; do sleep 2; done
  echo "$PL_WHO pid $$ holding since $(date "+%H:%M:%S")" > "$PL_OWNER"
  "$@" &
  child=$!
  ( sleep "$PL_MAXHOLD"; echo "pointer_lock: held for ${PL_MAXHOLD}s, stopping the command" >&2; kill "$child" 2>/dev/null ) &
  watchdog=$!
  trap "kill $child 2>/dev/null" INT TERM
  wait "$child"; status=$?
  kill "$watchdog" 2>/dev/null
  : > "$PL_OWNER"
  exit $status
' pointer_lock "$@"
