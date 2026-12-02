#!/bin/sh
set -eu

script_dir=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cd "$script_dir/../.."

cargo build --release --target-dir target

bundle=target/Clairo.app
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
install -m 755 target/release/clairo "$bundle/Contents/MacOS/clairo"
install -m 644 "$script_dir/Clairo.icns" "$bundle/Contents/Resources/Clairo.icns"
install -m 644 "$script_dir/Info.plist" "$bundle/Contents/Info.plist"
codesign --force --sign - "$bundle"

printf 'Built %s/%s\n' "$PWD" "$bundle"
