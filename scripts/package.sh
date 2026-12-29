#!/bin/sh
# Builds a release binary and packages it with documentation in dist/.
#
# Usage: scripts/package.sh [target-triple]
# Example: scripts/package.sh aarch64-unknown-linux-musl
set -eu

if [ "$#" -gt 1 ]; then
    echo "usage: $0 [target-triple]" >&2
    exit 2
fi

cd "$(dirname "$0")/.."

target=${1:-$(rustc -vV | sed -n 's/^host: //p')}
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
out_dir=${PACKAGE_OUT_DIR:-dist}
target_dir=${CARGO_TARGET_DIR:-target}

cargo build --release --locked --target "$target" --target-dir "$target_dir"

name="rust-ptt-$version-$target"
mkdir -p "$out_dir"
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT

# Copy only these files so that keys and other local files stay out.
mkdir "$staging/$name"
binary=rust-ptt
case "$target" in *windows*) binary=rust-ptt.exe ;; esac
cp "$target_dir/$target/release/$binary" "$staging/$name/$binary"
chmod 755 "$staging/$name/$binary"
cp README.md LICENSE CHANGELOG.md docs/DEPLOYMENT.md "$staging/$name/"

tar -czf "$out_dir/$name.tar.gz" -C "$staging" "$name"

cd "$out_dir"
if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$name.tar.gz" > "$name.tar.gz.sha256"
else
    shasum -a 256 "$name.tar.gz" > "$name.tar.gz.sha256"
fi

echo "Created $out_dir/$name.tar.gz"
echo "Created $out_dir/$name.tar.gz.sha256"
