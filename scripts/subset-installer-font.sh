#!/bin/sh
# Regenerate the small subset of Fusion Pixel used by the Windows installer UI.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
src="$root/crates/app/assets/fonts/fusion-pixel-12px-proportional-zh_hans.ttf"
out="$root/crates/installer/assets/installer-font.ttf"
chars=$(mktemp)
trap 'rm -f "$chars"' EXIT
python3 - "$root/crates/installer/src/text.rs" > "$chars" <<'PY'
import pathlib
import sys

text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
wanted = set(chr(c) for c in range(32, 127))
for ch in text:
    if ord(ch) >= 32:
        wanted.add(ch)
chars = sorted(wanted)
chars.append("\u25cf")
sys.stdout.write("".join(chars))
PY
pyftsubset "$src" --text-file="$chars" --output-file="$out" \
    --name-IDs='*' --notdef-outline --layout-features=''
printf 'Wrote %s (%s bytes)\n' "$out" "$(wc -c < "$out")"
