#!/usr/bin/env bash
# Builds SRPM + RPM into ~/rpmbuild (offline-capable: all crates are vendored).
set -euo pipefail
cd "$(dirname "$0")/.."
NAME=monkeyone
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
TOP=$(rpm --eval %_topdir)
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$TOP"/{SOURCES,SPECS}

# 1) source tarball (tracked files only)
git archive --format=tar.gz --prefix="$NAME-$VERSION/" -o "$TOP/SOURCES/$NAME-$VERSION.tar.gz" HEAD

# 2) vendored crates, crates for other systems replaced by empty stubs
cargo vendor --locked --versioned-dirs -q "$WORK/vendor" >/dev/null
for d in "$WORK"/vendor/windows* "$WORK"/vendor/winapi*; do
  [ -d "$d" ] || continue
  find "$d" -mindepth 1 -maxdepth 1 ! -name Cargo.toml ! -name .cargo-checksum.json -exec rm -rf {} +
  mkdir -p "$d/src"; : > "$d/src/lib.rs"
  python3 - "$d/.cargo-checksum.json" <<'PY'
import json, sys
p = sys.argv[1]; j = json.load(open(p)); j["files"] = {}; json.dump(j, open(p, "w"))
PY
done
tar -C "$WORK" -cJf "$TOP/SOURCES/$NAME-$VERSION-vendor.tar.xz" vendor

# 3) build
sed "s/^Version:.*/Version:        $VERSION/" packaging/$NAME.spec > "$TOP/SPECS/$NAME.spec"
# neutral build host instead of this machine's hostname
rpmbuild -ba --define "_buildhost localhost" "$TOP/SPECS/$NAME.spec"
echo
ls -lh "$TOP"/RPMS/*/$NAME-$VERSION-* "$TOP"/SRPMS/$NAME-$VERSION-*
