#!/bin/bash
# try.sh IMAGE FILE: installs a .deb, or takes an AppImage, on a clean system in Docker, and starts it on a
# display nobody sees. It passes once the window is there with something drawn in it.
#   packaging/linux/try.sh debian:12 dist/aleph-rust_0.3.3_amd64.deb
# A picture of the window stays beside FILE when SHOT names a folder.
set -euo pipefail
image=$1 file=$(realpath "$2") shot=${SHOT:-$(mktemp -d)}
docker run --rm -i -v "$file:/try/$(basename "$file"):ro" -v "$(realpath "$shot"):/shot" -e NAME="${image//[:\/]/-}" "$image" bash -s <<'IN'
set -euo pipefail
file=$(echo /try/*)
exec 3>&1 > /tmp/log 2>&1
trap 'code=$?; [ $code = 0 ] || { tail -40 /tmp/log >&3; echo "$NAME: $(basename "$file") FAILED" >&3; }' EXIT
if command -v apt-get; then
  export DEBIAN_FRONTEND=noninteractive
  apt-get update
  if [[ $file = *.deb ]]; then
    # First and alone, so that what it depends on is all that comes with it.
    apt-get install -y --no-install-recommends "$file"
    ldd /usr/bin/aleph-rust
    for lib in EGL.so.1 GL.so.1 X11.so.6 X11-xcb.so.1 Xcursor.so.1 Xi.so.6 Xrender.so.1 xkbcommon.so.0 xkbcommon-x11.so.0 wayland-client.so.0 wayland-egl.so.1; do
      ldconfig -p | grep "lib$lib"
    done
    start=(aleph-rust)
  else
    apt-get install -y --no-install-recommends libegl1 libgl1 libx11-6 libx11-xcb1 libxcursor1 libxi6 libxrender1
  fi
  apt-get install -y --no-install-recommends xvfb x11-utils x11-apps imagemagick libgl1-mesa-dri libegl-mesa0 procps
else
  dnf install -y --setopt=install_weak_deps=False libglvnd-egl libglvnd-glx libX11 libX11-xcb libXcursor libXi libXrender \
    xorg-x11-server-Xvfb xwininfo xwd ImageMagick mesa-dri-drivers mesa-libEGL mesa-libGL procps-ng
fi
if [[ $file = *.AppImage ]]; then
  # Docker lends no FUSE.
  export APPIMAGE_EXTRACT_AND_RUN=1
  start=("$file")
fi
"${start[@]}" --help | grep 'aleph-rust --mcp'
Xvfb :9 -screen 0 1280x860x24 & sleep 2
export DISPLAY=:9 LIBGL_ALWAYS_SOFTWARE=1
"${start[@]}" &
for _ in $(seq 40); do
  sleep 0.5
  xwininfo -root -tree | grep 'Aleph (Rust demo)' || continue
  sleep 2
  xwd -silent -root > /tmp/window.xwd
  convert=$(command -v magick || command -v convert)
  "$convert" xwd:/tmp/window.xwd "/shot/$NAME.png"
  colors=$("$convert" "/shot/$NAME.png" -format %k info:)
  pgrep -f aleph-rust
  echo "$colors colors"
  [ "$colors" -gt 100 ]
  if [[ $file = *.deb ]]; then apt-get remove -y aleph-rust; [ ! -e /usr/bin/aleph-rust ]; fi
  chmod a+rw "/shot/$NAME.png"
  echo "$NAME: $(basename "$file") starts" >&3
  exit 0
done
echo "No window came"; exit 1
IN
