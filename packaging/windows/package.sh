#!/usr/bin/env bash
# The Windows test build: one folder people unpack and run (portable.txt
# keeps the data beside the programs), as a zip. Git Bash on the runner.
#
#   dist/sc-watch/
#   dist/sc-watch-rust-<commit>-windows-x86_64.zip (a release: sc-watch-<version>-...)
#
# Run from the repository root after
#   cargo build --release --locked -p scw-app -p scw-watch -p scw-ui
# and, for the licences, cargo about generate (licenses/third-party.html).
set -euo pipefail
cd "$(dirname "$0")/../.."

commit=$(git rev-parse --short HEAD)
version=$(tr -d '[:space:]' < VERSION)
# A release names its archives by version (the release workflow sets this);
# a test build by commit.
name="${SCW_PACKAGE_NAME:-sc-watch-rust-$commit}"
out=dist/sc-watch
rm -rf dist
mkdir -p "$out/licenses"
for bin in sc-watch sc-watch-watcher sc-watch-ui; do
  cp "target/release/$bin.exe" "$out/$bin.exe"
done
cp starter_list.json "$out/"
cp LICENSE "$out/LICENSE.txt"
if [ -f dist-licenses.html ]; then cp dist-licenses.html "$out/licenses/third-party.html"; fi
sed -e "s/@COMMIT@/$commit/" -e "s/@VERSION@/$version/" packaging/windows/README.txt | sed 's/$/\r/' >"$out/README.txt"
printf '%s\r\n' \
  'While this file is here, sc-watch keeps everything it saves (its database,' \
  'settings, audits and logs) in the "data" folder next to it, so the whole' \
  'tool is this one folder.' \
  '' \
  'Delete this file to keep that data in %LOCALAPPDATA%\sc-watch instead.' >"$out/portable.txt"

archive="$name-windows-x86_64.zip"
(cd dist && 7z a -tzip -bso0 "$archive" sc-watch)
echo "dist/$archive"
