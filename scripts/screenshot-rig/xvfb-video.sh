#!/usr/bin/env bash
# Usage: bash xvfb-video.sh /absolute/path/to/toolbar_smoke [twm executable]
# Full desktop: bash xvfb-video.sh --fullscreen /path/to/Jedi-test-binary [twm executable]
set -eu
if [[ "$1" == --fullscreen ]]; then
  shift
  export JEDI_TEST_XVFB_VIDEO=1
  export RECOVERY_RUNNER="$(realpath "$(dirname "$0")/../test-toolbar-xvfb.py")"
fi
binary=$(realpath "$1")
wm=${2:-}
if [[ -n "$wm" ]]; then wm=$(realpath "$wm"); fi
export HOME=$(mktemp -d)
export XDG_RUNTIME_DIR="$HOME/runtime" XDG_DATA_HOME="$HOME/data" XDG_CACHE_HOME="$HOME/cache" XDG_CONFIG_HOME="$HOME/config"
mkdir -m 700 "$XDG_RUNTIME_DIR"
unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11 GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1
cd "$HOME"
printf 'RandomPlacement\nNoTitle\n' > twmrc
xvfb-run -a -s "-screen 0 640x480x24 -nolisten tcp -noreset" dbus-run-session -- bash -eu -s "$binary" "$wm" <<'INNER'
read -r JEDI_TEST_XVFB_PID < "/tmp/.X${DISPLAY#:}-lock"
export JEDI_TEST_XVFB_PID
test "$(cat "/proc/$JEDI_TEST_XVFB_PID/comm")" = Xvfb
if [[ -n "$2" ]]; then
  "$2" -f twmrc &
  sleep 0.5
fi
python - <<'PY'
import ctypes as c
x = c.CDLL('libX11.so.6')
x.XOpenDisplay.restype = c.c_void_p
d = c.c_void_p(x.XOpenDisplay(None))
assert d.value
x.XDefaultRootWindow.restype = c.c_ulong
root = c.c_ulong(x.XDefaultRootWindow(d))
x.XSetWindowBackground(d, root, c.c_ulong(0x00ff00))
x.XClearWindow(d, root)
x.XSync(d, 0)
x.XCloseDisplay(d)
PY
if [[ "${JEDI_TEST_XVFB_VIDEO:-}" == 1 ]]; then
  mkdir -p "$XDG_CONFIG_HOME" "$HOME/Pictures"
  printf 'XDG_PICTURES_DIR="$HOME/Pictures"\n' > "$XDG_CONFIG_HOME/user-dirs.dirs"
  timeout 45s python "$RECOVERY_RUNNER" "$1"
else
  "$1"
fi
INNER
