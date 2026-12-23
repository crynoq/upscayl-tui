#!/usr/bin/env bash
# Builds upscayl-tui and installs it to /usr/local/bin.
#
#   ./install.sh                      install for all users (asks for sudo)
#   PREFIX=~/.local ./install.sh      install for yourself only
#   ./install.sh --uninstall          remove it (use the same PREFIX)

set -euo pipefail

name=upscayl-tui
prefix=${PREFIX:-/usr/local}
bin_dir=$prefix/bin
src_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)

die() {
    echo "error: $*" >&2
    exit 1
}

# Uses sudo only if the target folder is not writable.
as_needed() {
    local dir=$bin_dir
    while [[ ! -e $dir ]]; do
        dir=$(dirname -- "$dir")
    done
    if [[ -w $dir ]]; then
        "$@"
    else
        command -v sudo >/dev/null || die "$dir is not writable and sudo is missing"
        sudo "$@"
    fi
}

case ${1:-} in
    "") ;;
    --uninstall)
        [[ -e $bin_dir/$name ]] || die "$bin_dir/$name is not installed"
        as_needed rm -- "$bin_dir/$name"
        echo "Removed $bin_dir/$name"
        exit 0
        ;;
    -h | --help)
        sed -n '2,6s/^# \{0,1\}//p' "${BASH_SOURCE[0]}"
        exit 0
        ;;
    *) die "unknown option $1 (see --help)" ;;
esac

command -v cargo >/dev/null ||
    die "cargo was not found. Install Rust from https://rustup.rs, and run this script without sudo."

echo "Building $name..."
cargo build --release --locked --manifest-path "$src_dir/Cargo.toml" --target-dir "$src_dir/target"

echo "Installing to $bin_dir..."
as_needed mkdir -p -- "$bin_dir"
as_needed install -m 755 -- "$src_dir/target/release/$name" "$bin_dir/$name"
echo "Installed $bin_dir/$name"

case ":$PATH:" in
    *":$bin_dir:"*) ;;
    *) echo "note: $bin_dir is not in your PATH" ;;
esac
if ! command -v upscayl-bin >/dev/null && ! command -v upscayl >/dev/null; then
    echo "note: Upscayl was not found. $name needs its engine: https://upscayl.org"
fi
command -v exiftool >/dev/null ||
    echo "note: exiftool was not found. It is only needed to copy image metadata."
