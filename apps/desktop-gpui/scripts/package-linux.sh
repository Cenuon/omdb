#!/bin/sh
# Build a Linux x64 tarball and, when dpkg-deb is available, a .deb package.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname "$0")/../../.." && pwd)
VERSION=$(awk -F '"' '/^version = / { print $2; exit }' "$ROOT/apps/desktop-gpui/Cargo.toml")
OUT_DIR=$ROOT/dist/desktop-gpui
STAGE_NAME=Omdb-$VERSION-linux-x64
STAGE=$OUT_DIR/$STAGE_NAME
BIN=$ROOT/apps/desktop-gpui/target/release/omdb

if [ "${SKIP_BUILD:-0}" != "1" ]; then
  cargo build --release --manifest-path "$ROOT/apps/desktop-gpui/Cargo.toml"
fi

if [ ! -f "$BIN" ]; then
  echo "missing build output: $BIN" >&2
  exit 1
fi

rm -rf "$STAGE"
mkdir -p "$STAGE"

cp "$BIN" "$STAGE/Omdb"
chmod +x "$STAGE/Omdb"
cp "$ROOT/LICENSE" "$ROOT/NOTICE" "$ROOT/README.md" "$STAGE/"
cp "$ROOT/apps/desktop-gpui/assets/omdb.desktop" "$STAGE/"
cp "$ROOT/apps/desktop-gpui/assets/AppIcon.png" "$STAGE/omdb.png"

TARBALL=$OUT_DIR/$STAGE_NAME.tar.gz
rm -f "$TARBALL"
tar -C "$OUT_DIR" -czf "$TARBALL" "$STAGE_NAME"

echo "packaged Omdb $VERSION for linux-x64"
echo "  $STAGE"
echo "  $TARBALL"

if command -v dpkg-deb >/dev/null 2>&1; then
  DEB_ROOT=$OUT_DIR/deb-root
  rm -rf "$DEB_ROOT"
  install -Dm755 "$BIN" "$DEB_ROOT/usr/bin/Omdb"
  install -Dm644 "$ROOT/apps/desktop-gpui/assets/omdb.desktop" \
    "$DEB_ROOT/usr/share/applications/omdb.desktop"
  install -Dm644 "$ROOT/apps/desktop-gpui/assets/AppIcon.png" \
    "$DEB_ROOT/usr/share/icons/hicolor/1024x1024/apps/omdb.png"
  install -Dm644 "$ROOT/LICENSE" "$DEB_ROOT/usr/share/doc/omdb/LICENSE"
  install -Dm644 "$ROOT/NOTICE" "$DEB_ROOT/usr/share/doc/omdb/NOTICE"
  mkdir -p "$DEB_ROOT/DEBIAN"
  cat > "$DEB_ROOT/DEBIAN/control" <<EOF
Package: omdb
Version: $VERSION
Architecture: amd64
Maintainer: Cenuon <cenuon@users.noreply.github.com>
Installed-Size: $(du -sk "$DEB_ROOT/usr" | awk '{ print $1 }')
Depends: libc6, libfontconfig1, libfreetype6, libxkbcommon0, libwayland-client0
Section: utils
Priority: optional
Homepage: https://github.com/Cenuon/omdb
Description: Omdb - Oh My Database
 A native Rust + GPUI database client. Browse schemas, run queries, and
 inspect Redis, SQL, and document databases from one desktop app.
EOF
  DEB=$OUT_DIR/$STAGE_NAME.deb
  rm -f "$DEB"
  dpkg-deb --build --root-owner-group "$DEB_ROOT" "$DEB" >/dev/null
  rm -rf "$DEB_ROOT"
  echo "  $DEB"
else
  echo "dpkg-deb not found; skipped .deb" >&2
fi