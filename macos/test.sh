#!/bin/sh
# Runs the program by itself, each part of the scenario in a process and a
# folder of its own, several at the same time.
#   macos/test.sh [part …]      all parts when none is named
#   macos/test.sh perf          only numbers; build with --release and -c release first
# VERBOSE=1 shows what passed too, JOBS says how many run at once.
cd "$(dirname "$0")" || exit 1
base=${DENDROLITH_TMP:-$(mktemp -d)}
mkdir -p "$base"
base=$(cd "$base" && pwd -P)
if [ "${1:-}" = --one ]; then
  tmp="$base/$2"
  rm -rf "$tmp"
  mkdir -p "$tmp"
  from=made
  case $2 in perf*) from=big ;; esac
  cp -Rc "$base/$from" "$tmp/folder"
  # The remotes are its own too.
  [ $from = big ] || grep -rlF "$base/made" "$tmp/folder" --include=config --include=gitconfig | while read -r f; do sed -i '' "s|$base/made|$tmp/folder|g" "$f"; done
  export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL="$tmp/folder/gitconfig"
  export DENDROLITH_SUPPORT="$tmp/support" DENDROLITH_FOLDER="$tmp/folder" DENDROLITH_SHOTS="$base/pictures"
  export DENDROLITH_REPORT="$tmp/report.txt" DENDROLITH_RUN="$2" DENDROLITH_LANGUAGE="${DENDROLITH_LANGUAGE:-en}"
  "${DENDROLITH_BIN:-.build/debug/Dendrolith}" > "$tmp/out.txt" 2>&1 &
  pid=$!
  n=0
  while kill -0 $pid 2> /dev/null; do
    sleep 0.2
    n=$((n + 1))
    if [ $n -gt $((${LIMIT:-60} * 5)) ]; then
      sample $pid 1 -file "$tmp/sample.txt" > /dev/null 2>&1
      kill -9 $pid
      echo "TOOK TOO LONG" >> "$DENDROLITH_REPORT"
      break
    fi
  done
  wait $pid 2> /dev/null
  code=$?
  {
    if [ -n "${VERBOSE:-}" ]; then cat "$DENDROLITH_REPORT"; else grep -vE '^  ok ' "$DENDROLITH_REPORT" | tr '\n' '\r' | sed 's/\r  \([0-9]* ms\)\rALL OK\r/ \1, ok\r/' | tr '\r' '\n'; fi
    grep -E "Fatal|fatal|panicked|overflow|Assertion|NSException|unrecognized|Unable to simultaneously" "$tmp/out.txt" | head -5
  } > "$tmp/said.txt" 2>&1
  cat "$tmp/said.txt"
  exit $code
fi
if [ $# -eq 0 ]; then
  set -- $(sed -n '/static let parts/,/^    \]/p' Sources/Dendrolith/Scenario.swift | grep -oE '\("[a-z]+"' | tr -d '("')
fi
export DENDROLITH_TMP="$base"
[ -d "$base/made" ] && [ "$base/made" -nt made.sh ] || ./made.sh "$base/made"
case $1 in perf*)
  # One at a time, or they measure each other.
  export DENDROLITH_BIN="${DENDROLITH_BIN:-.build/release/Dendrolith}" JOBS=1
  [ -d "$base/big" ] && [ "$base/big" -nt big.py ] || python3 big.py "$base/big"
  [ "$1" != perf ] || set -- perf-history perf-changes perf-nested ;;
esac
printf '%s\n' "$@" | xargs -P "${JOBS:-5}" -n 1 ./test.sh --one
code=$?
echo "in $base"
exit $code
