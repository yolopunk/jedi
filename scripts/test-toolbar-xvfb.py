"""Run via xvfb-run -a dbus-run-session -- timeout 35s python ... <Jedi test binary>.

Use a disposable HOME and XDG directories, GDK_BACKEND=x11 and no WAYLAND_DISPLAY.
The test binary must be built with cargo test --locked --features custom-protocol --no-run.
"""

import os
from pathlib import Path
import re
import subprocess
import sys


def verify_display():
    display = os.environ.get("DISPLAY", "")
    if (
        not re.fullmatch(r":[1-9][0-9]+", display)
        or "WAYLAND_DISPLAY" in os.environ
        or os.environ.get("GDK_BACKEND") != "x11"
        or "xvfb-run." not in os.environ.get("XAUTHORITY", "")
    ):
        sys.exit("Expected an isolated xvfb-run display")
    pid = int(Path(f"/tmp/.X{display[1:]}-lock").read_text())
    server = Path("/proc", str(pid))
    if (
        (server / "exe").resolve().name != "Xvfb"
        or display.encode() not in (server / "cmdline").read_bytes().split(b"\0")
    ):
        sys.exit("Refusing non-Xvfb display")
    return pid


def main(binary):
    server = verify_display()
    steps = []
    video = None
    with subprocess.Popen(
        [binary, "recover_recording_toolbar", "--ignored", "--nocapture"],
        stdout=subprocess.PIPE,
        text=True,
        env=dict(os.environ, JEDI_TEST_XVFB_HOTKEY="1"),
    ) as child:
        for line in child.stdout:
            print(line, end="", flush=True)
            if line.startswith("VIDEO "):
                video = Path(line[6:].strip()).resolve()
            if line.strip() == "WAIT select":
                if verify_display() != server:
                    sys.exit("Display server changed")
                action = ["key", "ctrl+a"]
                inset = {"near": 10, "aligned": 8}.get(os.environ.get("JEDI_TEST_OVERLAY"))
                if inset:
                    action = ["mousemove", str(inset), str(inset), "mousedown", "1", "sleep", "0.1",
                              "mousemove", str(640-inset), str(480-inset), "sleep", "0.1", "mouseup", "1"]
                subprocess.run(["xdotool", *action], check=True, timeout=2)
            click = re.fullmatch(r"WAIT (?:record|confirm) (\d+) (\d+)", line.strip())
            if click:
                x, y = click.groups()
                if verify_display() != server or int(x) >= 640 or int(y) >= 480:
                    sys.exit("Unexpected Xvfb target")
                subprocess.run(["xdotool", "mousemove", x, y, "click", "1"], check=True, timeout=2)
            if line.strip() in ("WAIT shortcut hidden", "WAIT shortcut destroyed"):
                if verify_display() != server:
                    sys.exit("Display server changed")
                steps.append(line.strip().split()[-1])
                subprocess.run(
                    ["xdotool", "key", "--delay", "70", "ctrl+shift+F12"],
                    check=True,
                    timeout=2,
                )
        if child.wait():
            sys.exit("Recovery test failed")
        if "JEDI_TEST_CANCEL_BEFORE_START" in os.environ:
            if video or steps or list(Path("Pictures").rglob("*.mp4")):
                sys.exit("Cancelled recording left an output")
            return
        if steps != ["hidden", "destroyed"]:
            sys.exit("Incomplete shortcut recovery test")
    if os.environ.get("JEDI_TEST_XVFB_VIDEO") == "1":
        if not video or video.parent != Path.cwd() / "Pictures" / "jedi":
            sys.exit("Expected isolated recording")
        inspect_video(video)


def inspect_video(video):
    raw = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-i", str(video),
        "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1",
    ], timeout=10)
    w, h = {"near": (620, 460), "aligned": (624, 464)}.get(
        os.environ.get("JEDI_TEST_OVERLAY"), (640, 480))
    actual = subprocess.check_output([
        "ffprobe", "-v", "error", "-select_streams", "v:0", "-show_entries",
        "stream=width,height", "-of", "csv=p=0:s=x", str(video),
    ], timeout=5, text=True).strip()
    if actual != f"{w}x{h}":
        sys.exit(f"Unexpected video dimensions {actual}, expected {w}x{h}")
    print("Verified video dimensions", actual)
    size = w * h * 3
    if not raw or len(raw) % size:
        sys.exit("Invalid recording size")
    clean = []
    if raw:
        first = raw[:size]
        bad = [i for i, (r, g, b) in enumerate(zip(first[0::3], first[1::3], first[2::3]))
               if r >= 20 or g <= 235 or b >= 20]
        if bad:
            print("Unexpected pixels", len(bad), min(i % w for i in bad), max(i % w for i in bad),
                  bad[0] // w, bad[-1] // w, list(first[bad[0]*3:bad[0]*3+3]))
    for offset in range(0, len(raw), size):
        frame = raw[offset:offset + size]
        clean.append(max(frame[0::3]) < 20 and min(frame[1::3]) > 235 and max(frame[2::3]) < 20)
    print("Decoded Xvfb frames (G=green X=other):", "".join("G" if v else "X" for v in clean))
    if len(clean) < 8 or not all(clean):
        sys.exit("Unexpected pixels in recording")


if __name__ == "__main__":
    main(sys.argv[1])
