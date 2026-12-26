#!/bin/bash
# pack.sh FOLDER OUT: makes a .deb and an AppImage, in OUT, of FOLDER, which holds the program and its licenses.
# Runs inside in.sh's system. ../pack.sh calls it.
set -euo pipefail
from=$1 out=$2 here=packaging/linux
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
work=$(mktemp -d); trap 'rm -r "$work"' EXIT
umask 022

# What both hold: /usr as it is once installed.
usr() {
  install -D "$from/aleph-rust" "$1/bin/aleph-rust"
  install -Dm644 $here/aleph-rust.desktop "$1/share/applications/aleph-rust.desktop"
  install -Dm644 packaging/aleph-rust.svg "$1/share/icons/hicolor/scalable/apps/aleph-rust.svg"
  install -Dm644 packaging/aleph-rust.png "$1/share/icons/hicolor/256x256/apps/aleph-rust.png"
  mkdir -p "$1/share/doc/aleph-rust"
  cp -r "$from/licenses/." "$1/share/doc/aleph-rust"
  chmod -R u=rwX,go=rX "$1"
}

deb=$work/deb
usr "$deb/usr"
rm "$deb/usr/share/doc/aleph-rust/LICENSE"
cat > "$deb/usr/share/doc/aleph-rust/copyright" <<END
aleph-rust, https://github.com/sandbranch/aleph-rust

It is free software under the GNU General Public License, version 3 or later:
/usr/share/common-licenses/GPL-3 on a Debian system.

What it is built with has licenses of its own. They are in this folder, in
THIRD-PARTY-RUST.txt, THIRD-PARTY-ONNXRUNTIME.txt and fonts.
END
chmod 644 "$deb/usr/share/doc/aleph-rust/copyright"
# What the program is linked with is read from it. The rest it opens by name once it runs.
mkdir "$work/debian"; touch "$work/debian/control"
linked=$(cd "$work" && dpkg-shlibdeps -O deb/usr/bin/aleph-rust | sed -n 's/^shlibs:Depends=//p')
mkdir "$deb/DEBIAN"
cat > "$deb/DEBIAN/control" <<END
Package: aleph-rust
Version: $version
Architecture: amd64
Maintainer: sandbranch <sandbranch@users.noreply.github.com>
Installed-Size: $(du -sk "$deb/usr" | cut -f1)
Depends: $linked, libegl1, libgl1, libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libxrender1
Recommends: git, xdg-utils, xdg-desktop-portal
Section: editors
Priority: optional
Homepage: https://github.com/sandbranch/aleph-rust
Description: Aleph's outliner in Rust, a demo
 Opens a workspace of the note-taking program Aleph, a folder of Org files,
 and edits it. It draws its own window and holds no browser.
END
(cd "$deb" && find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums)
dpkg-deb --root-owner-group -Zxz --build "$deb" "$out/aleph-rust_${version}_amd64.deb"

app=$work/Aleph.AppDir
usr "$app/usr"
install $here/AppRun "$app/AppRun"
ln -s usr/share/applications/aleph-rust.desktop usr/share/icons/hicolor/256x256/apps/aleph-rust.png "$app"
ln -s aleph-rust.png "$app/.DirIcon"
# For the desktops that lack them: AppRun says when.
mkdir "$app/usr/lib"
for lib in libxkbcommon libxkbcommon-x11 libxcb-xkb; do
  file=$(readlink -f /usr/lib/x86_64-linux-gnu/$lib.so.?)
  so=$(objdump -p "$file" | awk '/SONAME/{print $2}')
  install -m644 "$file" "$app/usr/lib/$so"
  cp "$(echo /usr/share/doc/$lib*/copyright | cut -d' ' -f1)" "$app/usr/share/doc/aleph-rust/THIRD-PARTY-$lib.txt"
done
ARCH=x86_64 /opt/appimage/tool --appimage-extract-and-run --no-appstream --runtime-file /opt/appimage/runtime \
  "$app" "$out/aleph-rust-$version-linux-x86_64.AppImage"
