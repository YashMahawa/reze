#!/bin/sh
# Turn WORKDIR/raw (from capture.sh) into the website and README pictures:
#   export.sh PATH/TO/AppRun WORKDIR
set -eu
app=$1 work=$2 here=$(cd "$(dirname "$0")" && pwd)
site=$here/../../website/assets/media readme=$here/../assets/readme raw=$work/raw
q="-define webp:method=6 -quality 84"
# out name, source, crop WxH+X+Y in 3840x2160 pixels, widths
out() { name=$1 src=$2 crop=$3; shift 3
  for w in "$@"; do magick "$raw/$src.png" -crop "$crop" +repage -resize "${w}x" $q "$site/$name-$w.webp"; done; }
full=3840x2160+0+0 phone=1520x1720+0+0
for s in light dark black; do
  out contrast-$s contrast-$s $full 960 1440 2160 2880
  out narrow-contrast-$s narrow-contrast-$s $phone 760 1140 1520
done
for s in light dark; do
  for m in read live source split; do
    out $m-$s $m-$s $full 960 1440 2160 2880
    out narrow-$m-$s narrow-$m-$s $phone 760 1140 1520
  done
  out export-$s export-$s "${EXPORT:-1280x1592+1280+298}" 430 644 1000
  out agent-$s agent-$s $full 960 1440 2160 2880
  out narrow-agent-$s narrow-agent-$s $phone 760 1140 1520
  out mermaid-$s sampling-$s "${MERMAID:-2600x560+912+1570}" 700 1176 2000
  out narrow-mermaid-$s narrow-end-$s "${NARROW_MERMAID:-1140x420+190+1214}" 570 1140
  for p in red fuchsia marigold; do
    n=$p; [ $p = red ] && n=reze
    out theme-$n-$s theme-$p-$s $full 960 1440 2160
    out settings-$n-$s settings-$p-$s "${SETTINGS:-2120x1616+860+272}" 700 1060 1600
    out narrow-theme-$n-$s narrow-theme-$p-$s $phone 760 1140 1520
    out narrow-settings-$n-$s narrow-settings-$p-$s "${NARROW_SETTINGS:-1426x1578+47+70}" 713 1070 1426
  done
done
"$app" engine export "$work/Study notes/Signals/Fourier series.md" "$work/page.pdf"
pdftoppm -r 200 -f 1 -l 1 -png "$work/page.pdf" "$work/page"
for w in 560 827 1240; do magick "$work"/page-*1.png -resize ${w}x $q "$site/pdf-page-$w.webp"; done
cp "$site/pdf-page-827.webp" "$readme/pdf-page.webp"

one() { magick "$raw/$2.png" -crop "${4:-$full}" +repage -resize "$3x" $q "$readme/$1.webp"; }
one read-light read-light 1920
one live-mode live-light 1920
one step-card end-light 1920
one settings-appearance settings-red-light 1600 "${SETTINGS:-2120x1616+860+272}"
one palette-reze-light theme-red-light 1280
one palette-fuchsia-light theme-fuchsia-light 1280
one palette-marigold-light theme-marigold-light 1280
[ -f "$raw/edit-light.png" ] && one agent-edit edit-light 1920
magick -delay 200 "$raw/read-light.png" "$raw/live-light.png" "$raw/source-light.png" "$raw/split-light.png" \
  -resize 1280x -colors 160 -loop 0 -layers Optimize "$readme/modes.gif"
