#!/bin/bash
# Usage: ANDROID_SERIAL=... sh measure.sh <label>. Open a long note in Reze first; reports go to $OUT (default /tmp).
# Tap positions are for a 1080x2400 screen: change the x values and y=303 for another device.
# Scroll the open note in each mode and report frames, CPU and memory.
S=${OUT:-/tmp}; A="adb -s ${ANDROID_SERIAL:?set ANDROID_SERIAL to the device from adb devices}"; label=$1
focused(){ $A shell 'dumpsys window 2>/dev/null | grep mCurrentFocus' | grep -q dev.agichaos.reze; }
ticks(){ $A shell "cat /proc/$1/stat" | awk '{print $14+$15}'; }
for mode in Read:669 Live:159 Source:414; do
  name=${mode%:*}; x=${mode#*:}
  focused || { echo "Reze not in front; stopping"; exit 1; }
  $A shell input swipe 540 700 540 1900 300; sleep 1
  $A shell input tap $x 303; sleep 4
  pid=$($A shell pidof dev.agichaos.reze | awk '{print $1}')
  $A shell dumpsys gfxinfo dev.agichaos.reze reset >/dev/null
  t0=$(ticks $pid); s0=$(date +%s.%N)
  for i in 1 2 3 4 5 6; do focused || exit 1; $A shell 'input swipe 540 1900 540 700 180; sleep 0.6; input swipe 540 1900 540 700 180; sleep 0.6'; done
  for i in 1 2 3 4 5 6; do focused || exit 1; $A shell 'input swipe 540 700 540 1900 180; sleep 0.6; input swipe 540 700 540 1900 180; sleep 0.6'; done
  t1=$(ticks $pid); s1=$(date +%s.%N)
  $A shell dumpsys gfxinfo dev.agichaos.reze > $S/$label-$name-gfx.txt
  $A shell dumpsys meminfo dev.agichaos.reze > $S/$label-$name-mem.txt
  echo "== $label $name"
  grep -m12 -E "Total frames|Janky frames:|^(50th|90th|95th|99th) (gpu )?percentile|Number Slow UI|Number Missed Vsync" $S/$label-$name-gfx.txt
  awk -v a=$t0 -v b=$t1 -v s=$s0 -v e=$s1 'BEGIN{printf "CPU: %.0f%% of one core\n", (b-a)/100/(e-s)*100}'
  grep -E "TOTAL PSS|Native Heap:|Java Heap:|Graphics:" $S/$label-$name-mem.txt
done
