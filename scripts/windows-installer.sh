#!/bin/sh
# Complete the Windows package: add docs to the NSH payload, rebuild the zip,
# and compile the NSIS installer into dist/windows/Cuprum-setup.exe.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"

dist=dist/windows
stage=$dist/Cuprum
if [ ! -d "$stage" ]; then
    echo "missing $stage; run nsh package --target windows --out $dist first" >&2
    exit 1
fi

install -m 0644 LICENSE "$stage/LICENSE"
install -m 0644 README.md "$stage/README.md"
install -m 0644 README.zh-CN.md "$stage/README.zh-CN.md"
mkdir -p "$stage/docs/third-party"
install -m 0644 docs/FEATURES.md "$stage/docs/FEATURES.md"
install -m 0644 docs/third-party/terracotta.md "$stage/docs/third-party/terracotta.md"
install -m 0644 LICENSE "$dist/LICENSE"

rm -f "$dist/Cuprum.zip"
if command -v zip >/dev/null 2>&1; then
    ( cd "$dist" && zip -qr Cuprum.zip Cuprum )
elif command -v powershell.exe >/dev/null 2>&1; then
    powershell.exe -NoProfile -Command \
        "Compress-Archive -LiteralPath '$stage' -DestinationPath '$dist/Cuprum.zip' -CompressionLevel Optimal"
else
    echo "zip or powershell.exe is required to build Cuprum.zip" >&2
    exit 1
fi

# NSH also writes an Inno Setup script; the NSIS script in this repository
# replaces it.
rm -f "$dist/Cuprum.iss"

app_json="$stage/nsh/app.json"
app_text=$(cat "$app_json") || {
    echo "missing $app_json" >&2
    exit 1
}
rest=${app_text#*'"version"'}
if [ "$rest" = "$app_text" ]; then
    echo "version missing from $app_json" >&2
    exit 1
fi
version=${rest#*'"'}
version=${version%%'"'*}
if [ -z "$version" ]; then
    echo "version missing from $app_json" >&2
    exit 1
fi
base=${version%%-*}
base=${base%%+*}
case "$base" in
    *.*.*) ;;
    *)
        echo "unsupported version '$version' in $app_json" >&2
        exit 1
        ;;
esac
rest=${base#*.}
case "$rest" in
    *.*.*)
        echo "unsupported version '$version' in $app_json" >&2
        exit 1
        ;;
esac
major=${base%%.*}
minor=${rest%%.*}
patch=${rest#*.}
for part in "$major" "$minor" "$patch"; do
    case "$part" in
        ''|*[!0-9]*)
            echo "unsupported version '$version' in $app_json" >&2
            exit 1
            ;;
    esac
done
version_num="$major.$minor.$patch.0"

makensis_cmd=${MAKENSIS:-}
if [ -z "$makensis_cmd" ]; then
    if command -v makensis >/dev/null 2>&1; then
        makensis_cmd=makensis
    elif command -v makensis.exe >/dev/null 2>&1; then
        makensis_cmd=makensis.exe
    else
        echo "NSIS (makensis) is required to build Cuprum-setup.exe" >&2
        exit 1
    fi
elif ! command -v "$makensis_cmd" >/dev/null 2>&1; then
    echo "MAKENSIS=$makensis_cmd not found" >&2
    exit 1
fi

rm -f "$dist/Cuprum-setup.exe" "$dist/Cuprum-core.exe"
( cd "$dist" && "$makensis_cmd" -V2 \
    -DAPP_VERSION="$version" -DAPP_VERSION_NUM="$version_num" \
    -DSETUP_OUT=../dist/windows/Cuprum-core.exe \
    ../../scripts/windows-installer.nsi )
if [ ! -f "$dist/Cuprum-core.exe" ]; then
    echo "makensis did not produce $dist/Cuprum-core.exe" >&2
    exit 1
fi

# Build the Win32 setup UI and embed the silent NSIS core and app icon.
export CUPRUM_NSIS_CORE="../../dist/windows/Cuprum-core.exe"
export CUPRUM_APP_ICON="../../dist/windows/Cuprum/nsh/icon.ico"
case "$(uname -s 2>/dev/null || echo unknown)" in
    Linux|Darwin)
        cargo xwin build --release -p cuprum-installer --target x86_64-pc-windows-msvc
        ;;
    *)
        cargo build --release -p cuprum-installer --target x86_64-pc-windows-msvc
        ;;
esac
target_dir=${CARGO_TARGET_DIR:-}
if [ -z "$target_dir" ]; then
    meta=$(cargo metadata --format-version 1 --no-deps 2>/dev/null || true)
    rest=${meta#*'"target_directory":"'}
    if [ "$rest" != "$meta" ]; then
        target_dir=${rest%%'"'*}
    fi
fi
if [ -z "$target_dir" ]; then
    target_dir="$root/target"
fi
ui="$target_dir/x86_64-pc-windows-msvc/release/cuprum-installer.exe"
if [ ! -f "$ui" ]; then
    echo "cargo did not produce $ui" >&2
    exit 1
fi
cp -f "$ui" "$dist/Cuprum-setup.exe"
rm -f "$dist/Cuprum-core.exe"

echo "windows package: $dist/Cuprum, $dist/Cuprum.zip, $dist/Cuprum-setup.exe"
