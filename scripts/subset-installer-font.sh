#!/bin/sh
# Regenerate the small font subsets used by the Windows installer UI:
# - installer-font.ttf: Fusion Pixel 12px subset covering ASCII + crates/installer/src/text.rs
# - installer-display.ttf: Cuprum Display ASCII + HUD punctuation subset
# - installer-mono.ttf: Cuprum Terminus ASCII + HUD punctuation subset
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
fonts="$root/crates/app/assets/fonts"
out_dir="$root/crates/installer/assets"

work_dir=$(mktemp -d)
cjk_chars="$work_dir/cjk.txt"
latin_chars="$work_dir/latin.txt"
trap 'rm -rf "$work_dir"' EXIT

python3 - "$root/crates/installer/src/text.rs" "$cjk_chars" "$latin_chars" <<'PY'
import pathlib
import sys

text = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
cjk_out = pathlib.Path(sys.argv[2])
latin_out = pathlib.Path(sys.argv[3])

wanted = set(chr(c) for c in range(32, 127))
for ch in text:
    if ord(ch) >= 32:
        wanted.add(ch)
chars = sorted(wanted)
chars.append("\u25cf")
cjk_out.write_text("".join(chars), encoding="utf-8")

latin = "".join(chr(c) for c in range(32, 127)) + "\u2026\u00b7\u2013\u2014\u00d7"
latin_out.write_text(latin, encoding="utf-8")
PY

subset() {
    src=$1
    chars_file=$2
    out=$3
    case "$src" in
        *.woff2)
            base=$(basename -- "$src" .woff2)
            cp "$src" "$work_dir/$base.woff2"
            woff2_decompress "$work_dir/$base.woff2" >/dev/null
            ttf="$work_dir/$base.ttf"
            ;;
        *)
            ttf="$src"
            ;;
    esac
    pyftsubset "$ttf" --text-file="$chars_file" --output-file="$out" \
        --name-IDs='*' --notdef-outline --layout-features=''
    printf 'Wrote %s (%s bytes)\n' "$out" "$(wc -c < "$out")"
}

subset "$fonts/fusion-pixel-12px-proportional-zh_hans.woff2" "$cjk_chars" "$out_dir/installer-font.ttf"
subset "$fonts/cuprum-display.woff2" "$latin_chars" "$out_dir/installer-display.ttf"
subset "$fonts/terminus-bold-latin.woff2" "$latin_chars" "$out_dir/installer-mono.ttf"
