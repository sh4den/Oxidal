#!/usr/bin/env bash
set -euo pipefail

version="$1"
binary="$2"
arch="$3"
out_dir="$4"

staging="$(mktemp -d)"
root="$staging/oxidal_${version}_${arch}"
mkdir -p "$root/DEBIAN" "$root/usr/bin" "$root/usr/share/applications" "$out_dir"
cp "$binary" "$root/usr/bin/oxidal"
chmod 755 "$root/usr/bin/oxidal"
cp "$(dirname "$0")/oxidal.desktop" "$root/usr/share/applications/oxidal.desktop"

for size in 16 32 48 64 128 256 512; do
  icon_dir="$root/usr/share/icons/hicolor/${size}x${size}/apps"
  mkdir -p "$icon_dir"
  cp "$(dirname "$0")/icons/${size}.png" "$icon_dir/oxidal.png"
done

cat > "$root/DEBIAN/control" <<EOF
Package: oxidal
Version: $version
Section: net
Priority: optional
Architecture: $arch
Maintainer: sh4den <69421356+sh4den@users.noreply.github.com>
Homepage: https://github.com/sh4den/Oxidal
Depends: libc6, libgcc-s1, libcap2, libdbus-1-3, libsystemd0, libudev1, libfontconfig1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libvulkan1
Recommends: libwayland-client0, gnome-keyring
Description: Cross-platform SSH, SFTP, FTP, S3 and serial terminal client
EOF

dpkg-deb --build --root-owner-group "$root" "$out_dir"
rm -rf "$staging"
