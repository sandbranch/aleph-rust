#!/bin/bash
# Runs this app on a virtual display that nobody sees. winit goes to X11 when
# WAYLAND_DISPLAY is empty, and DISPLAY is then Xvfb's.
exec env WAYLAND_DISPLAY= WAYLAND_SOCKET= XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1 xvfb-run -a -s "-screen 0 1280x860x24" "$@"
