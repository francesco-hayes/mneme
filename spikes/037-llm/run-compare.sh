#!/usr/bin/env bash
# Issue 037: run one model over the four meetings, mmap off, and log time and
# peak memory. Usage: run-compare.sh <model file stem> <short name>
# Meetings come from meetings.local (gitignored), one `short|folder` per line.
set -u
cd "$(dirname "$0")"
R="$HOME/Documents/Mneme"
while IFS='|' read -r short folder; do
  out="out/$2-$short.md"
  res=$( { SPIKE_NO_MMAP=1 /usr/bin/time -l ./target/release/enhance "models/$1.gguf" "$R/$folder" prompts/v0.md "$out" 24576; } 2>&1 )
  echo "$2 $short $(echo "$res" | grep '^model=' | sed 's/^model=[^ ]* //') peak_footprint=$(echo "$res" | awk '/peak memory footprint/ {printf "%.2fGB", $1/1e9}') $(echo "$res" | grep -m1 'panicked' )"
done < <(grep -v "^#" meetings.local)
