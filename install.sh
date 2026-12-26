#!/bin/sh
# Install or remove a user-level Cuprum on Linux. Installs under $HOME/.local
# by default; downloads the release tarball and verifies SHA256SUMS unless
# --from names a local tarball or extracted package directory.
set -eu

repo=Cuprum-Unknown/Cuprum
id=com.naroxeno.cuprum
prefix=""
version=""
from=""
uninstall=""

usage() {
    cat <<'EOF'
Usage: install.sh [OPTIONS]

Install Cuprum into the user's home directory (default: ~/.local).

Options:
  --from PATH        Install from a local Cuprum.tar.gz or extracted Cuprum directory.
  --version TAG      Download this release tag instead of the latest regular release.
  --prefix PATH      Install under PATH instead of $HOME/.local ($PREFIX also works).
  --uninstall        Remove installed program files, shortcuts and desktop entries.
  --help             Show this help.

Environment:
  PREFIX             Default installation prefix ($HOME/.local).
  XDG_DATA_HOME      Where desktop entries and icons are installed (default: $PREFIX/share).
EOF
}

fail() {
    printf 'install.sh: %s\n' "$*" >&2
    exit 1
}

cleanup() {
    if [ -n "${workdir:-}" ] && [ -d "$workdir" ]; then
        rm -rf -- "$workdir"
    fi
    if [ -n "${stage:-}" ] && [ -d "$stage" ]; then
        rm -rf -- "$stage"
    fi
    if [ -n "${desktop_tmp:-}" ] && [ -f "$desktop_tmp" ]; then
        rm -f -- "$desktop_tmp"
    fi
}
workdir=""
stage=""
desktop_tmp=""
trap cleanup 0
trap 'exit 1' INT TERM HUP

while [ $# -gt 0 ]; do
    case "$1" in
        --from)
            [ $# -ge 2 ] || fail "--from needs a path"
            from=$2
            shift 2
            ;;
        --from=*)
            from=${1#*=}
            shift
            ;;
        --version)
            [ $# -ge 2 ] || fail "--version needs a tag"
            version=$2
            shift 2
            ;;
        --version=*)
            version=${1#*=}
            shift
            ;;
        --prefix)
            [ $# -ge 2 ] || fail "--prefix needs a path"
            prefix=$2
            shift 2
            ;;
        --prefix=*)
            prefix=${1#*=}
            shift
            ;;
        --uninstall)
            uninstall=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            usage >&2
            fail "unknown argument: $1"
            ;;
    esac
done

if [ -z "$prefix" ]; then
    prefix=${PREFIX:-"${HOME:?HOME is not set}/.local"}
fi
case "$prefix" in
    /*) ;;
    *) prefix="$(pwd)/$prefix" ;;
esac
prefix=${prefix%/}
[ -n "$prefix" ] || prefix=/
data_home=${XDG_DATA_HOME:-"$prefix/share"}
libdir="$prefix/lib/cuprum"
bindir="$prefix/bin"
desktop_file="$data_home/applications/$id.desktop"
icon_file="$data_home/icons/hicolor/256x256/apps/$id.png"
metainfo_file="$data_home/metainfo/$id.metainfo.xml"

refresh_desktop_database() {
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$data_home/applications" >/dev/null 2>&1 || true
    fi
}

if [ -n "$uninstall" ]; then
    if [ -e "$libdir" ] && [ ! -x "$libdir/Cuprum" ]; then
        fail "refusing to remove unexpected directory $libdir"
    fi
    printf 'Removing Cuprum program files from %s\n' "$prefix"
    if [ -e "$libdir" ]; then
        rm -rf -- "$libdir"
    fi
    if [ -L "$bindir/cuprum" ]; then
        target=$(readlink "$bindir/cuprum" || true)
        if [ "$target" = "$libdir/Cuprum" ]; then
            rm -f -- "$bindir/cuprum"
        else
            printf 'Leaving %s (it points to %s)\n' "$bindir/cuprum" "$target" >&2
        fi
    elif [ -e "$bindir/cuprum" ]; then
        printf 'Leaving %s (not a symlink)\n' "$bindir/cuprum" >&2
    fi
    rm -f -- "$desktop_file" "$icon_file" "$metainfo_file"
    refresh_desktop_database
    printf 'Removed Cuprum. User data under %s/Cuprum was kept.\n' "$data_home"
    exit 0
fi

validate_archive() {
    archive=$1
    listing=$(tar -tzf "$archive") || fail "cannot read $archive"
    [ -n "$listing" ] || fail "empty archive: $archive"
    details=$(tar -tvzf "$archive") || fail "cannot read $archive"
    old_ifs=$IFS
    set -f
    IFS='
'
    for line in $details; do
        type=$(printf '%s' "$line" | cut -c1)
        case "$type" in
            -|d) ;;
            *) IFS=$old_ifs; set +f; fail "archive contains unsupported entry: $line" ;;
        esac
    done
    for entry in $listing; do
        case "$entry" in
            Cuprum|Cuprum/*|./Cuprum|./Cuprum/*) ;;
            *) IFS=$old_ifs; set +f; fail "archive path outside Cuprum/: $entry" ;;
        esac
        case "/$entry/" in
            */../*) IFS=$old_ifs; set +f; fail "unsafe archive path: $entry" ;;
        esac
    done
    IFS=$old_ifs
    set +f
}

extract_archive() {
    archive=$1
    validate_archive "$archive"
    workdir=$(mktemp -d "${TMPDIR:-/tmp}/cuprum-install.XXXXXX")
    if ! tar -xzf "$archive" -C "$workdir" --no-same-owner --no-same-permissions 2>/dev/null; then
        rm -rf -- "$workdir"
        workdir=$(mktemp -d "${TMPDIR:-/tmp}/cuprum-install.XXXXXX")
        tar -xzf "$archive" -C "$workdir" || fail "cannot extract $archive"
    fi
    if [ -d "$workdir/Cuprum" ]; then
        source_dir=$workdir/Cuprum
    else
        fail "archive does not contain Cuprum/"
    fi
}

if [ -n "$from" ]; then
    if [ -d "$from" ]; then
        if [ -f "$from/Cuprum" ] && [ -d "$from/nsh" ]; then
            source_dir=$from
        elif [ -f "$from/Cuprum/Cuprum" ] && [ -d "$from/Cuprum/nsh" ]; then
            source_dir=$from/Cuprum
        else
            fail "$from is not an extracted Cuprum package"
        fi
    elif [ -f "$from" ]; then
        extract_archive "$from"
    else
        fail "no such file or directory: $from"
    fi
else
    command -v curl >/dev/null 2>&1 || fail "curl is required to download a release"
    if [ -z "$version" ]; then
        effective=$(curl -fsSL --proto '=https' --proto-redir '=https' -o /dev/null -w '%{url_effective}' "https://github.com/$repo/releases/latest") \
            || fail "cannot find the latest Cuprum release"
        case "$effective" in
            "https://github.com/$repo/releases/tag/"*) version=${effective##*/} ;;
            *) fail "unexpected latest-release URL: $effective" ;;
        esac
    fi
    case "$version" in
        ""|*[!A-Za-z0-9._-]*) fail "invalid release tag: $version" ;;
    esac
    printf 'Installing Cuprum %s\n' "$version"
    workdir=$(mktemp -d "${TMPDIR:-/tmp}/cuprum-install.XXXXXX")
    base_url="https://github.com/$repo/releases/download/$version"
    http_code=$(curl -sSL --proto '=https' --proto-redir '=https' \
        -w '%{http_code}' -o "$workdir/SHA256SUMS" "$base_url/SHA256SUMS") \
        || fail "cannot download SHA256SUMS for $version"
    if [ "$http_code" = "200" ]; then
        expected=$(awk '$2 == "Cuprum.tar.gz" || $2 == "*Cuprum.tar.gz" { print $1; exit }' "$workdir/SHA256SUMS")
        case "$expected" in
            *[!0-9a-fA-F]*) expected="" ;;
        esac
        [ ${#expected} -eq 64 ] || fail "SHA256SUMS has no checksum for Cuprum.tar.gz"
    elif [ "$http_code" = "404" ]; then
        expected=""
        printf 'Warning: release %s has no SHA256SUMS; skipping checksum verification.\n' "$version" >&2
    else
        fail "cannot download SHA256SUMS for $version (HTTP $http_code)"
    fi
    curl -fsSL --proto '=https' --proto-redir '=https' -o "$workdir/Cuprum.tar.gz" "$base_url/Cuprum.tar.gz" \
        || fail "cannot download Cuprum.tar.gz for $version"
    if [ -n "$expected" ]; then
        if command -v sha256sum >/dev/null 2>&1; then
            actual=$(sha256sum "$workdir/Cuprum.tar.gz" | awk '{ print $1 }')
        elif command -v shasum >/dev/null 2>&1; then
            actual=$(shasum -a 256 "$workdir/Cuprum.tar.gz" | awk '{ print $1 }')
        else
            fail "sha256sum or shasum is required"
        fi
        expected=$(printf '%s' "$expected" | tr 'A-F' 'a-f')
        actual=$(printf '%s' "$actual" | tr 'A-F' 'a-f')
        [ "$expected" = "$actual" ] || fail "SHA-256 mismatch for Cuprum.tar.gz"
    fi
    extract_archive "$workdir/Cuprum.tar.gz"
fi

[ -f "$source_dir/Cuprum" ] && [ ! -L "$source_dir/Cuprum" ] && [ -x "$source_dir/Cuprum" ] \
    || fail "Cuprum executable missing from package: $source_dir"
[ -d "$source_dir/nsh" ] && [ ! -L "$source_dir/nsh" ] \
    || fail "nsh resources missing from package: $source_dir"
[ -f "$source_dir/$id.png" ] || fail "icon missing from package: $source_dir"
if [ -n "$(find "$source_dir" -type l -print -quit)" ]; then
    fail "package contains symbolic links: $source_dir"
fi

if [ -e "$libdir" ]; then
    [ -x "$libdir/Cuprum" ] || fail "refusing to replace unexpected directory $libdir"
fi
if [ -L "$bindir/cuprum" ]; then
    target=$(readlink "$bindir/cuprum" || true)
    [ "$target" = "$libdir/Cuprum" ] || fail "refusing to replace $bindir/cuprum"
elif [ -e "$bindir/cuprum" ]; then
    fail "refusing to replace existing file $bindir/cuprum"
fi

mkdir -p -- "$bindir" "$(dirname -- "$libdir")" "$data_home/applications" \
    "$data_home/icons/hicolor/256x256/apps" "$data_home/metainfo"
stage=$(mktemp -d "$(dirname -- "$libdir")/.cuprum-install.XXXXXX")
cp -a "$source_dir/." "$stage/"
chmod 755 "$stage/Cuprum"
backup=""
if [ -e "$libdir" ]; then
    backup="$libdir.old.$$"
    rm -rf -- "$backup"
    mv "$libdir" "$backup"
fi
if ! mv "$stage" "$libdir"; then
    if [ -n "$backup" ]; then
        mv "$backup" "$libdir"
    fi
    fail "cannot move installed files into $libdir"
fi
stage=""
if [ -n "$backup" ]; then
    rm -rf -- "$backup"
fi
ln -sfn "$libdir/Cuprum" "$bindir/cuprum"
install -m 0644 "$libdir/$id.png" "$icon_file"
if [ -f "$libdir/$id.metainfo.xml" ]; then
    install -m 0644 "$libdir/$id.metainfo.xml" "$metainfo_file"
fi

escaped=$(printf '%s' "$libdir/Cuprum" | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' -e 's/\$/\\$/g' -e 's/`/\\`/g' -e 's/%/%%/g')
desktop_tmp=$(mktemp "$data_home/applications/.cuprum-desktop.XXXXXX")
{
    printf '%s\n' '[Desktop Entry]'
    printf '%s\n' 'Type=Application'
    printf '%s\n' 'Name=Cuprum'
    printf 'Exec="%s"\n' "$escaped"
    printf 'Icon=%s\n' "$id"
    printf '%s\n' 'StartupWMClass=com.naroxeno.cuprum'
    printf '%s\n' 'Terminal=false'
    printf '%s\n' 'Categories=Utility;'
} > "$desktop_tmp"
chmod 644 "$desktop_tmp"
mv -f "$desktop_tmp" "$desktop_file"
desktop_tmp=""
refresh_desktop_database

printf 'Installed Cuprum to %s\n' "$libdir"
printf 'Launcher: %s/cuprum\n' "$bindir"
printf 'Desktop entry: %s\n' "$desktop_file"
case ":${PATH:-}:" in
    *":$bindir:"*) ;;
    *) printf 'Add %s to PATH to run cuprum from a shell.\n' "$bindir" ;;
esac
