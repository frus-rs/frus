#!/usr/bin/env bash
#
# `frus run` (hot reload) end to end on the desktop, the four checks of #288 (milestone 981).
#
# Creates an application with `frus create` whose counter counts by itself, runs it with
# `frus run`, and drives the run through its keys, as a developer would:
#
#   1. change the counter's label and save: "Patched", the same process, the count gone on;
#   2. save a change that does not compile: the error is said with the application's own file
#      and line, the application untouched;
#   3. fix it: patched again, still the same process;
#   4. `R`: a new process, the count started afresh;
#   5. `q`: neither the engine (`dx`) nor the application is left running.
#
# A screenshot (`s`) is taken after steps 0, 1, 3 and 4, into the output folder: the count
# they show is how the kept state is checked by eye. The script never blocks on the run's
# input, fails within seconds when `frus run` ends, and stops what it started.
#
# The first run installs the engine (about twenty minutes) and builds the application for it
# (ten more); later runs take a minute or two.
#
# Usage:  bash scripts/hot-reload-e2e.sh <frus program> <work folder> [frus checkout]
#
# The frus checkout defaults to this one; the application is built against it.
# Runs on Linux and macOS (it needs `pgrep`, `mkfifo` and `perl`).

set -u

if [ $# -lt 2 ]; then
  sed -n '3,25p' "$0"
  exit 2
fi
FRUS=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
WORK=$2
SRC=${3:-$(cd "$(dirname "$0")/.." && pwd)}
NAME=hotapp
APP=$WORK/$NAME
OUT=$WORK/out
mkdir -p "$WORK" "$OUT"

# ---- the application ----
rm -rf "$APP"
(cd "$WORK" && "$FRUS" create "$NAME" --frus-path "$SRC" --no-git > "$OUT/create.log" 2>&1) ||
  { echo "E2E-FAIL: frus create"; cat "$OUT/create.log"; exit 1; }
C=$APP/src/counter.rs
# Count by itself, so that a kept state shows as a count that went on.
perl -pi -e 's/^(\s*)CounterState::default\(\)/$1CounterState { count: 0, auto: true }/' "$C"
grep -q "auto: true" "$C" || { echo "E2E-FAIL: the counter's state did not take auto"; exit 1; }
cp "$C" "$OUT/counter.rs.orig"

# The program the engine runs is a copy under its build folder, its name given a hash.
PROGRAM="debug/[a-z]*/app/$NAME"
apppid() { pgrep -f "$PROGRAM" | head -1; }

LOG=$OUT/run.log
FIFO=$OUT/in
rm -f "$FIFO" "$LOG"
mkfifo "$FIFO"
RUN=

cleanup() {
  exec 3>&- 2>/dev/null
  if [ -n "$RUN" ] && kill -0 "$RUN" 2>/dev/null; then
    kill -TERM -- -"$RUN" 2>/dev/null || kill -TERM "$RUN" 2>/dev/null
  fi
  pkill -f "$PROGRAM" 2>/dev/null
  cp "$OUT/counter.rs.orig" "$C"
}
fail() { echo "E2E-FAIL: $*"; tail -40 "$LOG"; cleanup; exit 1; }
trap 'fail interrupted' INT TERM

# wait_for <pattern> <seconds> [from line]
wait_for() {
  local pattern=$1 seconds=$2 from=${3:-1} t=0
  while [ "$t" -lt "$seconds" ]; do
    if tail -n +"$from" "$LOG" | grep -q -- "$pattern"; then
      echo "seen after ${t}s: $pattern"
      return 0
    fi
    kill -0 "$RUN" 2>/dev/null || fail "frus run ended while waiting for '$pattern'"
    sleep 1
    t=$((t + 1))
  done
  fail "'$pattern' not seen within ${seconds}s"
}
lines() { wc -l < "$LOG" | tr -d ' '; }
shot() {
  local n
  n=$(lines)
  echo s >&3
  wait_for "Screenshot written" 20 "$((n + 1))"
}
edit() { perl -pi -e "$1" "$C"; }

cd "$APP" || exit 1
case $(uname -s) in Darwin) DEVICE=macos ;; *) DEVICE=linux ;; esac
# A process group of its own where `setsid` exists (Linux), so that a failed run is stopped whole.
if command -v setsid > /dev/null; then
  setsid "$FRUS" run -d "$DEVICE" < "$FIFO" > "$LOG" 2>&1 &
else
  "$FRUS" run -d "$DEVICE" < "$FIFO" > "$LOG" 2>&1 &
fi
RUN=$!
exec 3> "$FIFO"
echo "frus run pid $RUN"
wait_for "is running with hot reload" 3600
wait_for "first frame" 120
sleep 3
P0=$(apppid)
echo "application pid at start: $P0"
[ -n "$P0" ] || fail "no application process"
shot

# 1. The label.
n=$(lines)
edit 's/text\(format!\("\{\}", self\.count\)\)/text(format!("Count: {}", self.count))/'
grep -q 'Count: {}' "$C" || fail "the label's edit did not apply"
wait_for "Patched" 120 "$((n + 1))"
sleep 2
P1=$(apppid)
echo "application pid after patch 1: $P1"
[ "$P1" = "$P0" ] || fail "the application restarted on patch 1"
shot

# 2. A change that does not compile.
n=$(lines)
edit 's/format!\("Count: \{\}", self\.count\)/format!("Count: {}", self.count + "x")/'
wait_for "src/counter.rs:[0-9]*:[0-9]*: error" 120 "$((n + 1))"
sleep 2
[ "$(apppid)" = "$P0" ] || fail "the application did not survive the change that does not compile"

# 3. The fix.
n=$(lines)
edit 's/format!\("Count: \{\}", self\.count \+ "x"\)/format!("Count = {}", self.count)/'
wait_for "Patched" 120 "$((n + 1))"
sleep 2
P2=$(apppid)
echo "application pid after patch 2: $P2"
[ "$P2" = "$P0" ] || fail "the application restarted on patch 2"
shot

# 4. R: restart afresh.
n=$(lines)
echo R >&3
t=0
P3=
while [ "$t" -lt 600 ]; do
  P3=$(apppid)
  if [ -n "$P3" ] && [ "$P3" != "$P0" ]; then break; fi
  kill -0 "$RUN" 2>/dev/null || fail "frus run ended on R"
  sleep 1
  t=$((t + 1))
done
echo "application pid after R: ${P3:-none} (after ${t}s)"
{ [ -n "$P3" ] && [ "$P3" != "$P0" ]; } || fail "R did not start a new application"
kill -0 "$P0" 2>/dev/null && fail "the old application ($P0) still runs after R"
wait_for "first frame" 120 "$((n + 1))"
sleep 3
echo "applications running: $(pgrep -f "$PROGRAM" | wc -l | tr -d ' ')"
shot

# 5. q.
echo q >&3
exec 3>&-
t=0
while kill -0 "$RUN" 2>/dev/null && [ "$t" -lt 30 ]; do
  sleep 1
  t=$((t + 1))
done
wait "$RUN"
status=$?
echo "frus run exit status: $status"
sleep 1
left=$(pgrep -f "$PROGRAM"; pgrep -x dx)
[ -z "$left" ] || fail "left running after q: $left"
echo "q: frus run, dx and the application all ended after ${t}s"
cp "$OUT/counter.rs.orig" "$C"
mv "$APP"/frus_*.png "$OUT"/ 2> /dev/null
echo "screenshots in $OUT"
echo E2E-PASS
