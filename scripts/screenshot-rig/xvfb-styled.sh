#!/usr/bin/env bash
# After pnpm build and cargo test --locked --features custom-protocol --bin Jedi --no-run
# pass the printed test executable as the sole argument.
set -eu
bin=$(realpath "${1:?expected Jedi test binary}")
test -x "$bin"
HOME=$(mktemp -d /tmp/jedi-styled.XXXXXXXX)
export HOME
cd "$HOME" || exit 1
export XDG_DATA_HOME="$HOME/data" XDG_CACHE_HOME="$HOME/cache" XDG_CONFIG_HOME="$HOME/config" XDG_RUNTIME_DIR="$HOME/run"
mkdir -m 700 run data cache config Pictures
printf 'XDG_PICTURES_DIR="$HOME/Pictures"\n' > config/user-dirs.dirs
unset WAYLAND_DISPLAY
export GDK_BACKEND=x11 XDG_SESSION_TYPE=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1
case "${2:-export}" in
  export) scenario=styled_export_round_trip ;;
  ocr) scenario=ocr_review_round_trip ;;
  *) exit 2 ;;
esac
xvfb-run -a -s "-screen 0 1280x840x24 -nolisten tcp" dbus-run-session -- timeout 60s "$bin" "$scenario" --ignored --nocapture
