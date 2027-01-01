#!/bin/sh
# The container's one entry point (spec 031 B-3): first boot, the deploy
# step, then the supervisor, which is the app. In the single-container
# topology a container start is the deployment, so the cell's migrations
# run here, once, before anything serves (constitution IX: a deploy step,
# never a boot step; `serve` still refuses a store that is behind). The same
# step adopts the cell's manifest (spec 036 B-3): a container start is the
# deployment, so a widened or narrowed ceiling is ledgered here rather than
# meeting `serve` as a refusal. Nothing else runs in this shell; the
# supervisor is exec'd so it is PID 1's process and receives the signals the
# orchestrator sends.
#
# Until then this shell is PID 1, and the kernel drops a stop signal that
# PID 1 does not handle (spec 031 D-11). So a stop is taken here: first boot
# runs to its end, since half a key set is worth nothing; `migrate` is passed
# the signal and closes its store; and nothing starts after a stop.
# deploy/n3/replicas.yaml carries the same lines.
set -eu
child=
stop=
trap 'stop=1; [ -z "$child" ] || kill -TERM "$child" 2>/dev/null || :' TERM INT

rahi first-boot
[ -z "$stop" ] || exit 0

rahi migrate --adopt-manifest &
child=$!
# A stop that came before `child` was set.
[ -z "$stop" ] || kill -TERM "$child" 2>/dev/null || :
# The signal ends `wait` too, so wait until the child is gone.
while :; do
  code=0
  wait "$child" || code=$?
  kill -0 "$child" 2>/dev/null || break
done
child=
[ "$code" -eq 0 ] || exit "$code"
[ -z "$stop" ] || exit 0

exec rahi supervise
