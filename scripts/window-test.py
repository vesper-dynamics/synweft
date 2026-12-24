"""Smoke-test only a private, authenticated X display and a synthetic repository."""
import argparse
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import time


def field(value):
    return struct.pack(">H", len(value)) + value


def exercise(options, folder):
    auth = folder / "auth"
    auth.write_bytes(b"\xff\xff" + field(b"") + field(b"") +
                     field(b"MIT-MAGIC-COOKIE-1") + field(os.urandom(16)))
    env = dict(XAUTHORITY=str(auth), HOME=str(folder), XDG_RUNTIME_DIR=str(folder),
               PATH="/usr/bin:/bin", LANG="C.UTF-8", LIBGL_ALWAYS_SOFTWARE="1")
    if options.vulkan:
        env["VK_DRIVER_FILES"] = str(options.vulkan)

    def call(*args):
        return subprocess.check_output(args, env=env, timeout=10)

    repo = folder / "sample"
    call("git", "init", "-q", "-b", "main", repo)
    (repo / "example").write_text("sample")
    server = subprocess.Popen(
        [options.xvfb, "-screen", "0", "1120x760x24", "-auth", auth,
         "-nolisten", "tcp", "-displayfd", "1", "-noreset"],
        stdout=subprocess.PIPE, env=env)
    try:
        display = server.stdout.readline().decode().strip()
        if not display.isnumeric() or server.poll() is not None:
            raise RuntimeError("No private display")
        env["DISPLAY"] = ":" + display
        app = subprocess.Popen([options.binary, "--project", repo, "--repo", repo], env=env)
        try:
            window = call("xdotool", "search", "--sync", "--onlyvisible",
                          "--name", "Synweft").decode().splitlines()[0]
            call("xdotool", "windowfocus", window)
            time.sleep(0.75)

            def frame(name):
                time.sleep(0.22)
                if options.capture:
                    call("import", "-window", window, options.capture / (name + ".png"))
                return call("import", "-window", window, "-depth", "8", "rgb:-")

            def press(key):
                call("xdotool", "key", key)

            def click(x, y):
                call("xdotool", "mousemove", "--window", window, str(x), str(y), "click", "1")

            def command(query):
                press("ctrl+comma")
                time.sleep(0.15)
                call("xdotool", "type", query)
                time.sleep(0.1)
                press("Return")
                time.sleep(0.18)

            def current():
                return call("xdotool", "getwindowname", window).decode().strip()

            frame("project")
            click(42, 117)
            frame("tabs")
            if not current().endswith("example"):
                raise RuntimeError("Project file did not open in a tab")
            press("ctrl+Tab")
            time.sleep(0.2)
            if not current().endswith("greeting.rs"):
                raise RuntimeError("Tab did not restore sample")
            press("ctrl+Tab")
            time.sleep(0.2)
            press("ctrl+w")
            press("ctrl+b")
            time.sleep(0.2)
            initial = frame("edit")
            press("ctrl+2")
            chat = frame("chat")
            call("xdotool", "type", "A local note")
            press("Return")
            posted = frame("note")
            press("ctrl+3")
            review = frame("review")
            press("ctrl+Return")
            press("Escape")
            changed = frame("accepted")
            # Drag across "greeting" in the first line. Compare both sides of
            # a clipboard round trip to independent keyboard selection/typing.
            def editor(frame):
                return b"".join(frame[y * 3120:y * 3120 + 680 * 3]
                                for y in range(60, 405))

            call("xdotool", "mousemove", "--window", window, "87", "98",
                 "mousedown", "1", "mousemove", "--window", window, "164", "98",
                 "sleep", "0.10", "mouseup", "1")
            selected = frame("selection")
            press("ctrl+c")
            press("ctrl+Home")
            press("ctrl+Right")
            press("Right")
            press("ctrl+shift+Right")
            if editor(frame("keyboard")) != editor(selected):
                raise RuntimeError("Drag and keyboard selection disagree")
            press("ctrl+l")
            press("ctrl+v")
            pasted = frame("passage")
            press("ctrl+a")
            call("xdotool", "type", "greeting")
            if frame("typed") != pasted:
                raise RuntimeError("Expected the selected phrase in the composer")
            press("Return")
            press("Escape")
            press("ctrl+Home")
            press("Return")
            press("ctrl+2")
            frame("moved")
            press("ctrl+j")
            returned = frame("returned")
            press("ctrl+Home")
            press("Down")
            press("ctrl+Right")
            press("Right")
            press("ctrl+shift+Right")
            if editor(frame("expected")) != editor(returned) or editor(returned) == editor(selected):
                raise RuntimeError("Note did not return to the shifted phrase")
            press("ctrl+x")
            press("ctrl+v")
            press("ctrl+2")
            press("ctrl+j")
            frame("removed")
            press("ctrl+comma")
            menu = frame("menu")
            call("xdotool", "type", "line numbers")
            if frame("filter") == menu:
                raise RuntimeError("No search feedback")
            press("Return")
            frame("unnumbered")
            press("ctrl+4")
            git = frame("git")
            if len({initial, chat, posted, review, changed, git}) != 6:
                raise RuntimeError("Expected distinct views and input feedback")
            press("ctrl+4")
            press("F11")
            frame("focus")
            press("F11")
            time.sleep(0.2)
            call("xdotool", "mousemove", "--window", window, "690", "270", "mousedown", "1",
                 "mousemove", "--window", window, "636", "270", "sleep", "0.14", "mouseup", "1")
            frame("resized")
            prefs = folder / ".config/synweft/preferences-v1.json"
            if not 398 <= json.loads(prefs.read_text())["right"] <= 410:
                raise RuntimeError("Sidebar resize did not persist")
            def draft_pixels(frame):
                return b"".join(frame[y * 3120:y * 3120 + 600 * 3]
                                for y in range(85, 405))

            deleted = None
            for mode, keys in [("Vim", "dw"), ("Helix", "wd")]:
                command(mode)
                if json.loads(prefs.read_text())["keys"] != mode:
                    raise RuntimeError("Could not select " + mode)
                press("ctrl+Home")
                press("Down")
                before = frame(mode)
                call("xdotool", "type", keys)
                cut = frame(mode + "-cut")
                press("u")
                undo = frame(mode + "-undo")
                if draft_pixels(before) == draft_pixels(cut) or draft_pixels(cut) == draft_pixels(undo):
                    raise RuntimeError("Expected modal deletion and undo")
                if deleted is not None and deleted != draft_pixels(cut):
                    raise RuntimeError("Vim and Helix deleted different ranges")
                deleted = draft_pixels(cut)
                click(800, 551)
                focused = frame(mode + "-focused")
                call("xdotool", "type", "dhjkl")
                typing = frame(mode + "-chat")
                if typing == focused or draft_pixels(typing) != draft_pixels(focused):
                    raise RuntimeError("Composer typing did not stay in the conversation")
                press("ctrl+a")
                press("BackSpace")
                press("Escape")
            command("keymap code")
            if json.loads(prefs.read_text())["keys"] != "Code":
                raise RuntimeError("Multi-word keymap search failed")
            call("xdotool", "windowsize", window, "510", "400")
            press("ctrl+1")
            compact = frame("compact")
            if len(compact) != 510 * 400 * 3:
                raise RuntimeError("Resize did not reach the client")
            call("xdotool", "mousemove", "--window", window, "200", "210", "click", "5")
            if frame("scroll") == compact:
                raise RuntimeError("Wheel did not scroll narrow editor")
            press("ctrl+Home")
            home = frame("home")
            press("ctrl+alt+b")
            if frame("narrow-chat") == home:
                raise RuntimeError("Conversation unreachable on a narrow screen")
            press("Escape")
            press("ctrl+q")
            frame("discard")
            press("ctrl+shift+q")
            if app.wait(timeout=5) != 0:
                raise RuntimeError("Window failed to close cleanly")
        finally:
            if app.poll() is None:
                app.kill()
            app.wait()
        if options.portal:
            env["SYNWEFT_PRIVATE_X11"] = str(folder)
            subprocess.run(["dbus-run-session", "--", "/usr/bin/python3",
                            Path(__file__).resolve().with_name("save-test.py"),
                            Path(options.binary).resolve()], cwd=folder, env=env,
                           timeout=18, check=True)
    finally:
        server.terminate()
        server.wait(timeout=3)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--xvfb", default="Xvfb")
    parser.add_argument("--vulkan", type=Path, help="Optional Vulkan ICD file")
    parser.add_argument("--binary", default="./target/debug/synweft")
    parser.add_argument("--capture", type=Path, help="New directory for synthetic frames")
    parser.add_argument("--portal", action="store_true", help="Check saving with a private mock portal")
    args = parser.parse_args()
    if args.capture:
        args.capture.mkdir()
    with tempfile.TemporaryDirectory() as directory:
        exercise(args, Path(directory))
    print("PASS   Synweft virtual X11 input, review, Git, resize and exit")
