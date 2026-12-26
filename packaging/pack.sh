#!/bin/bash
# pack.sh OUT: packs the release build for the system it runs on, with its licenses, into the folder OUT.
# Needs cargo-about, and on Linux Docker: there it packs what linux/build.sh built. CI runs it (.github/workflows/build.yml).
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
# The version of ONNX Runtime that the ort crate links in.
onnx=v1.31.0
mkdir -p "$1"; out=$(cd "$1" && pwd)

licenses() {
  mkdir -p "$1/fonts"
  cp LICENSE README.md "$1"
  cp crates/aleph-desktop/assets/fonts/*-OFL.txt crates/aleph-desktop/assets/fonts/*-LICENSE.md "$1/fonts"
  cargo about generate -c packaging/about.toml packaging/about.hbs -m crates/aleph-desktop/Cargo.toml > "$1/THIRD-PARTY-RUST.txt"
  for f in LICENSE ThirdPartyNotices.txt; do
    curl -fsSL --retry 8 --retry-all-errors "https://raw.githubusercontent.com/microsoft/onnxruntime/$onnx/$f"; echo
  done > "$1/THIRD-PARTY-ONNXRUNTIME.txt"
}

case "$(uname -s)" in
  Linux)
    name=aleph-rust-$version-linux-$(uname -m); mkdir -p "$out/$name"
    cp target/linux/release/aleph-rust "$out/$name"; licenses "$out/$name/licenses"
    tar -C "$out" -czf "$out/$name.tar.gz" "$name"
    # In a folder that the system it runs in can see.
    packed=target/linux/packed; mkdir -p $packed; rm -f $packed/*.{deb,AppImage}
    rm -rf target/linux/folder; cp -r "$out/$name" target/linux/folder
    packaging/linux/in.sh packaging/linux/pack.sh target/linux/folder $packed
    cp $packed/* "$out" ;;
  Darwin)
    name=aleph-rust-$version-macos-$(uname -m); app="$out/$name/Aleph (Rust demo).app/Contents"
    mkdir -p "$app/MacOS"
    cp target/release/aleph-rust "$app/MacOS"
    sed "s/VERSION/$version/" packaging/Info.plist > "$app/Info.plist"
    licenses "$app/Resources/licenses"
    # Signed by nobody, which Apple silicon still asks for; Gatekeeper will ask about it.
    codesign --force --sign - "$out/$name/Aleph (Rust demo).app"
    codesign --verify --strict "$out/$name/Aleph (Rust demo).app"
    (cd "$out" && ditto -c -k --keepParent "$name" "$name.zip") ;;
  *)
    name=aleph-rust-$version-windows-x86_64; mkdir -p "$out/$name"
    cp target/release/aleph-rust.exe "$out/$name"; licenses "$out/$name/licenses"
    # Microsoft's C++ runtime, which not every Windows has. Visual Studio keeps it apart to be shipped beside a program.
    vs=$("/c/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe" -latest -products '*' -property installationPath)
    crt=$(find "$(cygpath -u "$vs")/VC/Redist/MSVC" -type d -path '*/x64/Microsoft.VC*.CRT' | sort -V | tail -1)
    cp "$crt"/{msvcp140,msvcp140_1,vcruntime140,vcruntime140_1}.dll "$out/$name"
    (cd "$out" && 7z a -bso0 "$name.zip" "$name") ;;
esac
rm -r "${out:?}/$name"
ls -l "$out"
