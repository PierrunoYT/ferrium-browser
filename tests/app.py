# Copyright (C) 2026 PierrunoYT
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

"""Uses Ferrium like a person, with real clicks and key presses.

    python3 tests/app.py target/release/ferrium [name of a test ...]

Pages come from a server in this script, and so do the filter rules. macOS needs `cliclick`, and
`/etc/hosts` must send the hosts `a.test`, `b.test`, `ads.test`, `bad.test` and `shop.test` to 127.0.0.1.
Linux needs `xdotool`, and `import` from ImageMagick for screenshots. Without a desktop, start this with
`dbus-run-session --`, or Ferrium waits about 30 seconds at every start. Windows needs nothing else, but the
program is `ferrium.exe`, and one test saves a file in your downloads and deletes it. Leave the mouse and the
keyboard alone meanwhile. Failed tests leave a screenshot in `target/app-test`.
"""

import json
import os
import plistlib
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import parse_qs, urlencode, urlparse

MAC = sys.platform == "darwin"
WINDOWS = sys.platform == "win32"
# WebKitGTK and WebView2 send all hosts below `localhost` to this computer by themselves.
DOMAIN = "test" if MAC else "localhost"
PORT = 8123
SHOTS = Path("target/app-test")
# The height of the title bar, which only counts as a part of the window on macOS, and of the toolbar.
TITLE_BAR = 32 if MAC else 0
TOOLBAR = 82

# What the arrow keys can reach in the menu of a tab if there are other tabs on both sides.
TAB_MENU = ["Pin tab", "Duplicate tab", "Mute tab", "Close tab", "Close other tabs", "Close tabs to the right"]

RULES = f"""! Title: Test rules
||ads.{DOMAIN}^
||bad.{DOMAIN}^$document
||shop.{DOMAIN}^$removeparam=utm
##.plain
shop.{DOMAIN}#@#.banner
a.{DOMAIN}##+js(set, probe, true)
b.{DOMAIN}##+js(set, probe, true)
"""
# With all of these in place, Ferrium downloads nothing.
LISTS = ["ublock-filters", "ublock-badware", "ublock-privacy", "ublock-quick-fixes", "ublock-unbreak",
         "easylist", "easyprivacy", "urlhaus", "peter-lowe"]

# WebView2 learns only from the finished page which elements to hide, about 0.1 seconds after it has loaded.
HIDING = "await new Promise(done => setTimeout(done, 500));" if WINDOWS else ""

# The page shows its state in its title, which is also the title of the window.
PAGE = """<!doctype html><meta charset="utf-8"><title>loading</title>
<style>body {{ margin: 0 }} a, iframe, button {{ display: block; width: 100%; height: 300px; border: 0 }}</style>
<script>const first = String(window.probe);</script>
{content}<div class="plain">ad</div><div class="banner">news</div>
<script>
addEventListener("load", async () => {{
  {hiding}
  const plain = getComputedStyle(document.querySelector(".plain")).display;
  const banner = getComputedStyle(document.querySelector(".banner")).display;
  document.title = "{name} probe=" + first + " plain=" + plain + " ads=" + (window.loaded ?? 0) + " banner=" + banner;
}});
</script>"""

# Starts a quiet tone, or ends it.
TONE = """
  if (window.context) {
    context.close();
    document.title = "silent";
  } else {
    window.context = new AudioContext();
    const tone = context.createOscillator();
    const volume = context.createGain();
    volume.gain.value = 0.01;
    tone.connect(volume).connect(context.destination);
    tone.start();
    document.title = "playing";
  }
"""

requests = []
# What forms have sent.
sent = []

if WINDOWS:
    import ctypes
    import msvcrt
    import struct
    import uuid
    import zlib
    from ctypes import wintypes

    user32 = ctypes.WinDLL("user32", use_last_error=True)
    gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
    kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
    for function in (user32.GetDC, user32.GetForegroundWindow, user32.GetAncestor, gdi32.CreateCompatibleDC,
                     gdi32.CreateCompatibleBitmap, gdi32.SelectObject, kernel32.CreateFileW):
        function.restype = wintypes.HANDLE
    # Otherwise, Windows changes all places and sizes if the screen is scaled.
    user32.SetProcessDpiAwarenessContext(wintypes.HANDLE(-4))

    # The names are those of `xdotool`. Letters and digits have the code of their character.
    KEYS = {"Tab": 0x09, "Return": 0x0D, "shift": 0x10, "ctrl": 0x11, "alt": 0x12, "Escape": 0x1B, "space": 0x20,
            "Prior": 0x21, "Next": 0x22, "Left": 0x25, "Up": 0x26, "Right": 0x27, "Down": 0x28, "super": 0x5B,
            "F5": 0x74, "equal": 0xBB, "comma": 0xBC}
    EXTENDED, RELEASED, CHARACTER = 1, 2, 4
    MOUSE = {("left", True): 0x2, ("left", False): 0x4, ("right", True): 0x8, ("right", False): 0x10}
    WM_CLOSE = 0x10

    class MouseInput(ctypes.Structure):
        _fields_ = [("x", wintypes.LONG), ("y", wintypes.LONG), ("data", wintypes.DWORD),
                    ("flags", wintypes.DWORD), ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]

    class KeyInput(ctypes.Structure):
        _fields_ = [("key", wintypes.WORD), ("scan", wintypes.WORD), ("flags", wintypes.DWORD),
                    ("time", wintypes.DWORD), ("extra", ctypes.c_size_t)]

    class AnyInput(ctypes.Union):
        _fields_ = [("mouse", MouseInput), ("key", KeyInput)]

    class Input(ctypes.Structure):
        _fields_ = [("kind", wintypes.DWORD), ("value", AnyInput)]

    def send(event):
        if not user32.SendInput(1, ctypes.byref(event), ctypes.sizeof(event)):
            raise ctypes.WinError(ctypes.get_last_error())

    def send_key(key, flags=0):
        # Without this, these count as keys of the number pad, which Shift changes.
        if KEYS["Prior"] <= key <= KEYS["Down"]:
            flags |= EXTENDED
        send(Input(1, AnyInput(key=KeyInput(key=key, scan=user32.MapVirtualKeyW(key, 0), flags=flags))))

    def send_text(text):
        for character in text:
            for flags in (CHARACTER, CHARACTER | RELEASED):
                send(Input(1, AnyInput(key=KeyInput(scan=ord(character), flags=flags))))
            time.sleep(0.005)

    def send_button(button, pressed):
        send(Input(0, AnyInput(mouse=MouseInput(flags=MOUSE[button, pressed]))))

    def turn_wheel(steps, pause):
        """Turns the mouse wheel, away from the user if the number is positive."""
        for _ in range(abs(steps)):
            turn = 120 if steps > 0 else -120
            send(Input(0, AnyInput(mouse=MouseInput(data=turn & 0xFFFFFFFF, flags=0x800))))
            time.sleep(pause)

    def text_of(window):
        text = ctypes.create_unicode_buffer(1024)
        user32.GetWindowTextW(wintypes.HWND(window), text, len(text))
        return text.value

    def window_of(process):
        """The window of the Ferrium with this process ID."""
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def look(window, _):
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(wintypes.HWND(window), ctypes.byref(owner))
            if (owner.value == process and user32.IsWindowVisible(wintypes.HWND(window))
                    and text_of(window).endswith("Ferrium")):
                found.append(window)
            return True

        user32.EnumWindows(look, 0)
        return found[0] if found else None

    def close_window(process):
        user32.PostMessageW(wintypes.HWND(window_of(process)), WM_CLOSE, 0, 0)

    def children(process, text):
        """The IDs of the processes that this one has started and that have the text in their command line."""
        condition = f"ParentProcessId={process} and CommandLine like '%{text}%'"
        return output("powershell", "-NoProfile", "-Command",
                      f'(Get-CimInstance Win32_Process -Filter "{condition}").ProcessId')

    def pixels_of_screen(x, y, width, height):
        """Four bytes for each pixel: blue, green, red and an unused one."""
        screen = wintypes.HDC(user32.GetDC(None))
        memory = wintypes.HDC(gdi32.CreateCompatibleDC(screen))
        bitmap = wintypes.HBITMAP(gdi32.CreateCompatibleBitmap(screen, width, height))
        before = wintypes.HANDLE(gdi32.SelectObject(memory, bitmap))
        copied = gdi32.BitBlt(memory, 0, 0, width, height, screen, x, y, 0x00CC0020)
        gdi32.SelectObject(memory, before)
        # A negative height puts the first row at the top.
        header = ctypes.create_string_buffer(struct.pack("<LllHHLLllLL", 40, width, -height, 1, 32, *[0] * 6))
        pixels = ctypes.create_string_buffer(width * height * 4)
        rows = gdi32.GetDIBits(memory, bitmap, 0, height, pixels, header, 0)
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(memory)
        user32.ReleaseDC(None, screen)
        return pixels.raw if copied and rows else b""

    def write_png(file, width, height, pixels):
        colors = bytearray(width * height * 3)
        for index in range(3):
            colors[index::3] = pixels[2 - index::4]
        rows = b"".join(b"\0" + colors[start:start + width * 3] for start in range(0, len(colors), width * 3))
        parts = [(b"IHDR", struct.pack(">LLBBBBB", width, height, 8, 2, 0, 0, 0)), (b"IDAT", zlib.compress(rows)),
                 (b"IEND", b"")]
        Path(file).write_bytes(b"\x89PNG\r\n\x1a\n" + b"".join(
            struct.pack(">L", len(data)) + kind + data + struct.pack(">L", zlib.crc32(kind + data))
            for kind, data in parts))

    def downloads_folder():
        folder = ctypes.c_wchar_p()
        name = uuid.UUID("374DE290-123F-4565-9164-39C4925E467B").bytes_le
        ctypes.OleDLL("shell32").SHGetKnownFolderPath(name, 0, None, ctypes.byref(folder))
        return Path(folder.value)

    def read_shared(file):
        """Reads a file without keeping Ferrium from replacing it meanwhile, unlike `open`."""
        handle = kernel32.CreateFileW(str(file), 0x80000000, 7, None, 3, 0, None)
        if handle == wintypes.HANDLE(-1).value:
            raise ctypes.WinError(ctypes.get_last_error())
        with open(msvcrt.open_osfhandle(handle, os.O_RDONLY), encoding="utf-8") as content:
            return content.read()


def url(host, path, **query):
    return f"http://{host}.{DOMAIN}:{PORT}/{path}" + (f"?{urlencode(query)}" if query else "")


class Server(BaseHTTPRequestHandler):
    def do_GET(self):
        host = self.headers["Host"].split(".")[0]
        address = urlparse(self.path)
        query = {name: values[0] for name, values in parse_qs(address.query).items()}
        requests.append((host, self.command, self.path, self.headers.get("Referer", ""), self.headers.get("Cookie", "")))
        name = address.path.strip("/")
        # The page before stays until this answers.
        time.sleep(float(query.get("late", 0)))
        if name == "redirect":
            self.send_response(302)
            self.send_header("Location", query["to"])
            self.end_headers()
            return
        if name == "file":
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", f'attachment; filename="{query["name"]}"')
            self.send_header("Content-Length", "4")
            self.end_headers()
            self.wfile.write(b"data")
            return
        content = ""
        if "link" in query:
            target = f' target="{query["target"]}"' if "target" in query else ""
            content += f'<a href="{query["link"].replace("&", "&amp;")}"{target}>link</a>'
        if "frame" in query:
            content += f'<iframe src="{query["frame"].replace("&", "&amp;")}"></iframe>'
        if "form" in query:
            target = f' target="{query["target"]}"' if "target" in query else ""
            content += (f'<form method="post" action="{query["form"].replace("&", "&amp;")}"{target}>'
                        '<input type="hidden" name="field" value="kept"><button>send</button></form>')
        if "popup" in query:
            # Tells what the popup says, and answers it.
            content += (f"<button onclick='window.open({json.dumps(query['popup'])})'>open</button>"
                        '<script>addEventListener("message", ({data, source}) => '
                        '{ fetch("heard?" + data); source.postMessage("answer", "*"); });</script>')
        if "talk" in query:
            content += ('<script>addEventListener("message", ({data}) => fetch("heard?" + data));'
                        f'opener?.postMessage("{name}", "*");</script>')
        if "fullscreen" in query:
            content += '<button onclick="document.documentElement.requestFullscreen()">fullscreen</button>'
        if "tick" in query:
            content += '<script>setInterval(() => fetch("tick?" + performance.now()), 100);</script>'
        if "cached" in query:
            content += '<script src="cached.js"></script>'
        if "wait" in query:
            # Keeps the page loading while it is there already.
            content += f'<img src="picture?late={query["wait"]}">'
        if "keep" in query:
            # Tells what the site has kept from the visit before, and by which page.
            content += (f'<script>fetch("stored?by={name}&had=" + localStorage.kept);'
                        f'localStorage.kept = "{name}";</script>')
        if "close" in query:
            content += f'<script>setTimeout(() => window.close(), {query["close"]});</script>'
        if "size" in query:
            # A page gets narrower when its content gets larger. Requests can overtake each other, so it tells when.
            content += (f'<script>const tell = () => fetch("width?of={name}&is=" + innerWidth'
                        ' + "&at=" + (performance.timeOrigin + performance.now()));'
                        'tell(); addEventListener("resize", tell);</script>')
        if "tone" in query:
            content += f"<button onclick='{TONE}'>play</button>"
        for number in range(int(query.get("ads", 0))):
            content += f'<script src="{url("ads", f"{number}.js")}"></script>'
        kind = "text/html"
        body = PAGE.format(name=name, content=content, hiding=HIDING)
        if name.endswith(".js"):
            kind, body = "text/javascript", "window.loaded = (window.loaded ?? 0) + 1;"
        body = body.encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        if name == "cached.js":
            self.send_header("Cache-Control", "max-age=3600")
        if "keep" in query:
            self.send_header("Set-Cookie", f"kept={name}; Max-Age=86400")
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        sent.append(self.rfile.read(int(self.headers.get("Content-Length", 0))))
        self.do_GET()

    def log_message(self, *_):
        pass


def seen(host, text=""):
    return [request for request in requests if request[0] == host and text in request[2]]


def output(*command):
    return subprocess.run(command, capture_output=True, text=True).stdout.strip()


def wait_for(what, check, seconds=15):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if result := check():
            return result
        time.sleep(0.1)
    # Keys that went elsewhere look like a page that does not open.
    if MAC:
        focus = ""
    elif WINDOWS:
        focus = f"; the window {text_of(user32.GetForegroundWindow())!r} has the keyboard"
    else:
        focus = f"; window {output('xdotool', 'getwindowfocus')} has the keyboard, not {app.window()}"
    raise AssertionError(f"{what}; the title is {app.title()!r}{focus}")


class App:
    def __init__(self, binary):
        self.binary = str(Path(binary).resolve())
        self.process = None
        self.home = Path(tempfile.mkdtemp(prefix="ferrium-app-test-"))
        name = "ferrium"
        info = Path(self.binary).parent.parent / "Info.plist"
        if info.exists():
            name = plistlib.loads(info.read_bytes())["CFBundleIdentifier"]
        self.profile = self.home / (f"Library/Application Support/{name}" if MAC else "data/ferrium")
        self.downloads = self.home / "Downloads"
        if WINDOWS:
            self.profile = self.home / "Ferrium"
            # WebView2 always takes the folder of the user.
            self.downloads = downloads_folder()
        elif not MAC:
            # Keeps the test out of the downloads of the user.
            (self.home / "config").mkdir()
            (self.home / "config/user-dirs.dirs").write_text(f'XDG_DOWNLOAD_DIR="{self.downloads}"\n')

    def script(self, text):
        return output("osascript", "-e", 'tell application "System Events" to tell (first process whose '
                      f"unix id is {self.process.pid})\n{text}\nend tell")

    def window(self):
        if WINDOWS:
            return window_of(self.process.pid)
        return output("xdotool", "search", "--onlyvisible", "--name", "Ferrium$").split("\n")[-1]

    def scale(self):
        """How many pixels of the screen are one of the window. Only used on Windows."""
        return user32.GetDpiForWindow(wintypes.HWND(self.window())) / 96

    def environment(self):
        # On macOS, this only moves the profile. WebKit keeps its data apart from the installed app itself.
        folders = ({"HOME": self.home} if MAC else {"LOCALAPPDATA": self.home} if WINDOWS
                   else {"XDG_DATA_HOME": self.home / "data", "XDG_CONFIG_HOME": self.home / "config"})
        return {**os.environ, **{name: str(folder) for name, folder in folders.items()}}

    def start(self, *addresses):
        self.process = subprocess.Popen([self.binary, *addresses], env=self.environment())
        wait_for("the window did not open", self.title, 90)
        self.focus()

    def focus(self):
        if MAC:
            self.script("set frontmost to true")
        elif WINDOWS:
            # Only the program that sent the last key may bring a window to the front. This one does nothing.
            send_key(0xE8)
            send_key(0xE8, RELEASED)
            window = self.window()
            user32.SetForegroundWindow(wintypes.HWND(window))
            wait_for("Ferrium did not come to the front", lambda: user32.GetForegroundWindow() == window)
        else:
            output("xdotool", "windowfocus", "--sync", self.window())

    def delete_profile(self):
        shutil.rmtree(self.profile, ignore_errors=True)
        return not self.profile.exists()

    def start_anew(self):
        self.stop()
        if WINDOWS:
            # The processes of WebView2 end a little later than Ferrium, and keep their files until then.
            wait_for("the profile is still in use", self.delete_profile, 30)
        else:
            self.delete_profile()
        (self.profile / "lists").mkdir(parents=True)
        for name in LISTS:
            text = RULES if name == LISTS[0] else "! Title: Empty\n"
            (self.profile / "lists" / f"{name}.txt").write_text(text)
        # As if Ferrium had just asked for the latest version.
        (self.profile / "latest-version.txt").write_text("0.0.1")
        self.start(url("a", "home"))
        if WINDOWS:
            # Ferrium has the rules before it opens the window.
            wait_title("home probe=true plain=none")
            # Virtual machines often have a small screen, which the window would not fit on.
            self.place(20, 40, 960, 640)
            return
        compiled = self.profile / "lists.compiled"
        wait_for("the rules were not compiled", lambda: compiled.exists() and "hiding" in compiled.read_text(), 60)
        wait_title("home")

    def stop(self):
        if self.process and self.process.poll() is None:
            # Ferrium also saves its tabs while it runs.
            if MAC:
                self.press("quit")
            elif WINDOWS:
                close_window(self.process.pid)
            else:
                self.process.terminate()
            try:
                self.process.wait(10)
            except subprocess.TimeoutExpired:
                self.process.kill()
                self.process.wait()
        self.process = None

    def title(self):
        if self.process is None or self.process.poll() is not None:
            return ""
        if MAC:
            return self.script("get name of window 1")
        window = self.window()
        if WINDOWS:
            return text_of(window) if window else ""
        return output("xdotool", "getwindowname", window) if window else ""

    def front_window(self):
        """The window that has the keyboard on Windows, if it is the one of Ferrium or a list in front of it."""
        front = user32.GetForegroundWindow()
        return front if user32.GetAncestor(wintypes.HWND(front), 3) == self.window() else None

    def check_keyboard(self):
        """Keeps keys away from other programs on Windows."""
        check(self.front_window(), "Ferrium is not in front")

    def key(self, keys):
        """Presses keys together, on Windows and Linux."""
        if WINDOWS:
            self.check_keyboard()
            codes = [KEYS.get(key) or ord(key.upper()) for key in keys.split("+")]
            for code in codes:
                send_key(code)
            # Nobody is faster, and Ferrium looks at Ctrl, Shift and Alt when it learns of the other key.
            time.sleep(0.05)
            for code in reversed(codes):
                send_key(code, RELEASED)
        else:
            output("xdotool", "key", keys)

    def press(self, action):
        if not MAC and not WINDOWS and not output("xdotool", "getwindowfocus"):
            # Without a window manager, the display sometimes takes the keyboard away from a new window.
            self.focus()
        if MAC:
            key = {"address": 'keystroke "l"', "back": 'keystroke "["', "forward": 'keystroke "]"',
                   "reload": 'keystroke "r"', "close tab": 'keystroke "w"', "quit": 'keystroke "q"',
                   "new tab": 'keystroke "t"', "first tab": 'keystroke "1"', "second tab": 'keystroke "2"',
                   "last tab": 'keystroke "9"', "settings": 'keystroke ","', "move left": "key code 116", "move right": "key code 121",
                   "mute": 'keystroke "m"', "private window": 'keystroke "n"',
                   "downloads": 'keystroke "l"', "duplicate": 'keystroke "k"', "reopen": 'keystroke "t"',
                   "zoom in": 'keystroke "="', "zoom reset": 'keystroke "0"', "bookmark": 'keystroke "d"',
                   "bookmarks": 'keystroke "b"', "reload without cache": 'keystroke "r"',
                   "history": 'keystroke "y"', "bookmarks bar": 'keystroke "b"'}[action]
            held = ("{control down, shift down}" if action.startswith("move")
                    else "{command down, shift down}" if action in ("private window", "duplicate", "reopen",
                                                                    "reload without cache", "bookmarks bar")
                    else "{command down, option down}" if action in ("downloads", "bookmarks")
                    else "control down" if action == "mute" else "command down")
            self.script(f"{key} using {held}")
        else:
            self.key({"address": "ctrl+l", "back": "alt+Left", "forward": "alt+Right",
                      "reload": "F5", "close tab": "ctrl+w", "new tab": "ctrl+t",
                      "first tab": "ctrl+1", "second tab": "ctrl+2", "last tab": "ctrl+9",
                      "settings": "ctrl+comma", "move left": "ctrl+shift+Prior", "move right": "ctrl+shift+Next",
                      "mute": "ctrl+m", "private window": "ctrl+shift+n",
                      "downloads": "ctrl+j", "duplicate": "ctrl+shift+k",
                      "reopen": "ctrl+shift+t", "zoom in": "ctrl+equal",
                      "zoom reset": "ctrl+0", "bookmark": "ctrl+d",
                      "bookmarks": "ctrl+shift+o", "reload without cache": "ctrl+shift+r",
                      "history": "ctrl+h", "bookmarks bar": "ctrl+shift+b"}[action])

    def type(self, text):
        """Types text on Windows and Linux."""
        if WINDOWS:
            self.check_keyboard()
            send_text(text)
        else:
            output("xdotool", "type", "--delay", "5", text)

    def arrow_down(self):
        self.script("key code 125") if MAC else self.key("Down")

    def press_control(self, name, times=1):
        """Presses a control in the settings."""
        self.press("settings")
        time.sleep(1)
        # The keyboard starts at the chosen search engine. On macOS, it only goes to text fields.
        steps, y = {"restore tabs": (1, 520), "delete site data": (2, 621)}[name]
        left, top, width, _ = self.bounds()
        # The settings are in the middle, and at most 800 wide.
        left += max(24, (width - 800) // 2)
        for _ in range(0 if MAC else steps):
            self.key("Tab")
            time.sleep(0.2)
        for _ in range(times):
            self.click(left + 68, top + y) if MAC else self.key("space")
            time.sleep(0.5)
        self.screenshot(name.replace(" ", "_"))

    def go(self, address, suggestion=False):
        """Opens an address, or the first suggestion for it."""
        self.press("address")
        time.sleep(0.5)
        self.script(f'keystroke "{address}"') if MAC else self.type(address)
        if suggestion:
            time.sleep(1)
            self.arrow_down()
        time.sleep(0.3)
        self.script("key code 36") if MAC else self.key("Return")

    def bounds(self):
        if MAC:
            numbers = self.script("get {position, size} of window 1").split(",")
        elif WINDOWS:
            _, inner = self.rectangles()
            numbers = [round(number / self.scale()) for number in inner]
        else:
            lines = output("xdotool", "getwindowgeometry", "--shell", self.window()).split("\n")
            values = dict(line.split("=") for line in lines)
            numbers = [values[name] for name in ("X", "Y", "WIDTH", "HEIGHT")]
        return [int(number) for number in numbers]

    def rectangles(self):
        """The place and size of the window on Windows, with its title bar and edges and without them."""
        window = wintypes.HWND(self.window())
        outer, inner, corner = wintypes.RECT(), wintypes.RECT(), wintypes.POINT()
        user32.GetWindowRect(window, ctypes.byref(outer))
        user32.GetClientRect(window, ctypes.byref(inner))
        user32.ClientToScreen(window, ctypes.byref(corner))
        return ([outer.left, outer.top, outer.right - outer.left, outer.bottom - outer.top],
                [corner.x, corner.y, inner.right, inner.bottom])

    def place(self, x, y, width, height):
        """Moves the window and changes its size."""
        if MAC:
            self.script(f"set position of window 1 to {{{x}, {y}}}\nset size of window 1 to {{{width}, {height}}}")
        elif WINDOWS:
            wanted = [round(number * self.scale()) for number in (x, y, width, height)]
            place = [number + outer - inner for number, outer, inner in zip(wanted, *self.rectangles())]
            # Leaves the order of the windows and the keyboard alone.
            user32.SetWindowPos(wintypes.HWND(self.window()), None, *place, 0x14)
        else:
            window = self.window()
            output("xdotool", "windowmove", window, str(x), str(y), "windowsize", window, str(width), str(height))

    def processes_of_pages(self):
        """The processes of WebKitGTK or WebView2 that show the toolbar and the pages."""
        if WINDOWS:
            engine = children(self.process.pid, "--embedded-browser-webview")
            return [int(process) for process in children(engine, "--type=renderer").split()] if engine else []
        lines = [line.split(None, 2) for line in output("ps", "-eo", "pid=,ppid=,args=").split("\n")]
        family = {str(self.process.pid)}
        # A parent can come after its children.
        for _ in range(10):
            family |= {pid for pid, parent, _ in lines if parent in family}
        return [int(pid) for pid, _, program in lines
                if pid in family and program.split()[0].endswith("/WebKitWebProcess")]

    def move_mouse(self, x, y):
        """Moves the mouse on Windows."""
        if not user32.SetCursorPos(round(x * self.scale()), round(y * self.scale())):
            raise ctypes.WinError(ctypes.get_last_error())

    def click_on_windows(self, x, y, button):
        self.move_mouse(x, y)
        time.sleep(0.3)
        send_button(button, True)
        time.sleep(0.05)
        send_button(button, False)

    def zoom_with_wheel(self, steps, pause=0.1):
        """Turns the mouse wheel above the page while Ctrl is pressed, on Windows."""
        left, top, *_ = self.bounds()
        self.move_mouse(left + 200, top + TOOLBAR + 150)
        self.check_keyboard()
        send_key(KEYS["ctrl"])
        turn_wheel(steps, pause)
        send_key(KEYS["ctrl"], RELEASED)

    def click(self, x, y):
        if MAC:
            output("cliclick", f"m:{x},{y}", "w:300", f"c:{x},{y}")
        elif WINDOWS:
            self.click_on_windows(x, y, "left")
        else:
            output("xdotool", "mousemove", str(x), str(y), "sleep", "0.3", "click", "1")

    def choose_in_tab_menu(self, place, name, pinned=0, wait=0):
        """Right-clicks the tab at this place, counted from zero, and chooses an entry after some seconds.
        `pinned` tells how many tabs are."""
        left, top, *_ = self.bounds()
        x = 44 * place + 22 if place < pinned else 44 * pinned + 220 * (place - pinned) + 80
        x, y = left + 6 + x, top + TITLE_BAR + 22
        if MAC:
            output("cliclick", f"m:{x},{y}", "w:300", f"rc:{x},{y}")
        elif WINDOWS:
            self.click_on_windows(x, y, "right")
        else:
            output("xdotool", "mousemove", str(x), str(y), "sleep", "0.3", "click", "3")
        time.sleep(1)
        self.screenshot("tab_menu")
        time.sleep(wait)
        if MAC:
            self.script(f'keystroke "{name}"')
        else:
            # GTK has no search by name in menus. Windows only looks at the first letter.
            for _ in range(TAB_MENU.index(name.replace("Unpin", "Pin")) + 1):
                self.key("Down")
                time.sleep(0.1)
        time.sleep(0.3)
        self.script("key code 36") if MAC else self.key("Return")
        time.sleep(0.5)

    def drag_tab(self, start, end):
        """Drags the tab at one place, counted from zero, to another one."""
        left, top, *_ = self.bounds()
        # Tabs are 220 wide as long as there is room.
        from_x, to_x = (left + 6 + 220 * place + 80 for place in (start, end))
        y = top + TITLE_BAR + 22
        steps = [from_x + (to_x - from_x) * step // 10 for step in range(1, 11)]
        if MAC:
            moves = [part for x in steps for part in (f"dm:{x},{y}", "w:30")]
            output("cliclick", f"m:{from_x},{y}", "w:300", f"dd:{from_x},{y}", "w:100", *moves, f"du:{to_x},{y}")
        elif WINDOWS:
            self.move_mouse(from_x, y)
            time.sleep(0.3)
            send_button("left", True)
            time.sleep(0.1)
            for x in steps:
                self.move_mouse(x, y)
                time.sleep(0.03)
            send_button("left", False)
        else:
            moves = [part for x in steps for part in ("mousemove", str(x), str(y), "sleep", "0.03")]
            output("xdotool", "mousemove", str(from_x), str(y), "sleep", "0.3", "mousedown", "1", "sleep", "0.1",
                   *moves, "mouseup", "1")

    def click_page(self):
        """Clicks what fills the top of the page."""
        # The page may still have to paint.
        time.sleep(0.5)
        left, top, *_ = self.bounds()
        self.click(left + 200, top + TITLE_BAR + TOOLBAR + 150)

    def click_shield(self):
        left, top, width, _ = self.bounds()
        self.click(left + width - 91, top + TITLE_BAR + 61)

    def shield(self):
        """What screen readers say about the shield."""
        return self.script("""
            set found to entire contents of window 1
            repeat with element in found
              try
                set said to description of element
                if said starts with "Block ads on this site" then return said
              end try
            end repeat""")

    def speaker(self):
        """The place of the button that mutes the first tab."""
        left, top, *_ = self.bounds()
        return left + 6 + 181, top + TITLE_BAR + 22

    def sound(self):
        """The pixels of the button that mutes the first tab. Screen readers on macOS do not see it, as it is a
        part of the tab."""
        x, y = self.speaker()
        # Without the edge of the button, which shows the keyboard focus.
        x, y, size = x - 8, y - 8, 16
        if MAC:
            png, bmp = str(self.home / "sound.png"), self.home / "sound.bmp"
            output("screencapture", "-x", "-R", f"{x},{y},{size},{size}", png)
            output("sips", "-s", "format", "bmp", png, "--out", str(bmp))
            content = bmp.read_bytes()
            pixels, depth = content[int.from_bytes(content[10:14], "little"):], content[28] // 8
        elif WINDOWS:
            place = [round(number * self.scale()) for number in (x, y, size, size)]
            pixels, depth = pixels_of_screen(*place), 4
        else:
            command = ["import", "-window", "root", "-crop", f"{size}x{size}+{x}+{y}", "-depth", "8", "rgb:-"]
            pixels, depth = subprocess.run(command, capture_output=True, check=True).stdout, 3
        assert pixels, "there is no picture of the button"
        # Nothing but the color of the tab.
        return b"" if pixels == pixels[:depth] * (len(pixels) // depth) else pixels

    def screenshot(self, name):
        SHOTS.mkdir(parents=True, exist_ok=True)
        file = str(SHOTS / f"{name}.png")
        if WINDOWS:
            width, height = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
            write_png(file, width, height, pixels_of_screen(0, 0, width, height))
            return
        program = "screencapture" if MAC else "import"
        if shutil.which(program):
            output(program, *(["-x", file] if MAC else ["-window", "root", file]))


def wait_title(text, seconds=15):
    wait_for(f"the page {text!r} did not appear", lambda: app.title().startswith(text), seconds)


def check(condition, message):
    if not condition:
        raise AssertionError(f"{message}; the title is {app.title()!r}; requests: {requests[-8:]}")


def check_no(host, text=""):
    # Something wrong may arrive late.
    time.sleep(0.5)
    check(not seen(host, text), f"the server got a request for {text or host!r}")


def test_blocks_ads_and_counts_them():
    app.go(url("a", "news", ads=3))
    wait_title("news probe=true plain=none ads=0")
    check_no("ads")
    if MAC:
        wait_for("the shield does not show 3", lambda: "3 blocked" in app.shield(), 30)
    app.go(url("a", "calm"))
    wait_title("calm")
    if MAC:
        wait_for("the shield still shows a number", lambda: app.shield() == "Block ads on this site", 30)


def test_hides_elements_from_the_first_page_on():
    app.start_anew()
    app.press("new tab")
    wait_title("New tab")
    app.go(url("a", "first"))
    wait_title("first probe=true plain=none")
    app.go(url("b", "trusted"))
    wait_title("trusted probe=true plain=none")
    app.click_shield()
    wait_title("trusted probe=undefined plain=block")
    # The page before has other rules.
    app.go(url("a", "second"))
    wait_title("second probe=true plain=none")
    app.go(url("b", "third"))
    wait_title("third probe=undefined plain=block")
    app.press("back")
    wait_title("second probe=true plain=none")
    app.press("forward")
    wait_title("third probe=undefined plain=block")
    # The other tests need the rules on this site.
    app.click_shield()
    wait_title("third probe=true plain=none")


def test_hides_nothing_because_of_exceptions():
    # The exception for another site must not hide the banner on this one.
    app.go(url("a", "harmless"))
    wait_title("harmless probe=true plain=none ads=0 banner=block")


def test_shows_a_notice_and_goes_past_it():
    app.go(url("a", "one"))
    wait_title("one")
    app.go(url("bad", "x"))
    wait_title("Page blocked")
    if MAC:
        wait_for("the shield does not show 1", lambda: "1 blocked" in app.shield(), 30)
    app.press("back")
    wait_title("one")
    app.go(url("bad", "y"))
    wait_title("Page blocked")
    app.go(url("b", "two"))
    wait_title("two")
    for key, name in (("back", "one"), ("forward", "two"), ("back", "one")):
        app.press(key)
        if WINDOWS:
            # WebView2 keeps the notice between these pages.
            wait_title("Page blocked")
            app.press(key)
        wait_title(name)
    check_no("bad")


def test_shows_the_notice_for_links_and_redirects():
    app.go(url("a", "start", link=url("bad", "x")))
    wait_title("start")
    app.click_page()
    wait_title("Page blocked")
    app.press("back")
    wait_title("start")
    # The server of the first address decides where this goes, so it is too late to keep it from answering.
    app.go(url("b", "redirect", to=url("bad", "y")))
    wait_title("Page blocked")
    app.press("reload")
    time.sleep(1)
    wait_title("Page blocked")
    app.press("back")
    wait_title("start")


def test_shows_an_error_for_a_missing_server():
    app.go(url("a", "before"))
    wait_title("before")
    # Nobody listens at this port.
    app.go(f"http://b.{DOMAIN}:{PORT + 1}/missing")
    wait_title(f"b.{DOMAIN}")
    time.sleep(1)
    check("missing" not in saved("history.jsonl"), "the history has a page that did not open")
    app.press("back")
    wait_title("before")


def test_reloads_without_the_cache():
    # On macOS, the cache may still have the script from another run of this test.
    app.go(url("a", "one", cached=1))
    wait_title("one")
    requests.clear()
    app.go(url("a", "two", cached=1))
    wait_title("two")
    check_no("a", "/cached.js")
    app.press("reload without cache")
    wait_for("the script came from the cache", lambda: seen("a", "/cached.js"))
    check(len(seen("a", "/two")) == 2, "the page did not load again")
    wait_title("two")


def test_opens_a_blocked_page_with_the_shield():
    app.go(url("bad", "trusted"))
    wait_title("Page blocked")
    app.click_shield()
    wait_title("trusted probe=undefined plain=block")
    wait_for("the page is not in the history", lambda: url("bad", "trusted") in saved("history.jsonl"))
    app.click_shield()
    wait_title("Page blocked")


def test_cleans_a_typed_address():
    app.go(url("a", "before"))
    wait_title("before")
    app.go(url("shop", "item", a=1, utm=2))
    wait_title("item")
    check(seen("shop", "/item?a=1"), "the rest of the address is missing")
    check_no("shop", "utm")
    app.press("back")
    wait_title("before")
    app.press("forward")
    wait_title("item")


def test_cleans_the_address_of_a_link():
    app.go(url("a", "links", link=url("shop", "deal", utm=1, a=2)))
    wait_title("links")
    app.click_page()
    wait_title("deal")
    check_no("shop", "utm")
    check(f"a.{DOMAIN}" in seen("shop", "/deal")[0][3], "the site did not learn where the visit comes from")
    app.press("back")
    wait_title("links")


def test_cleans_the_address_of_a_new_tab():
    app.go(url("a", "opener", link=url("shop", "offer", utm=1), target="_blank"))
    wait_title("opener")
    app.click_page()
    wait_title("offer")
    check_no("shop", "utm")
    app.press("close tab")
    wait_title("opener")


def test_cleans_the_address_of_a_background_tab():
    if not WINDOWS:
        # Only WebView2 opens these like popups.
        return
    app.go(url("a", "opener", link=url("shop", "behind", utm=1)))
    wait_title("opener")
    send_key(KEYS["ctrl"])
    try:
        app.click_page()
    finally:
        send_key(KEYS["ctrl"], RELEASED)
    wait_title("behind")
    check_no("shop", "utm")
    app.press("close tab")
    wait_title("opener")


def test_keeps_popups_connected():
    if not WINDOWS:
        # Only on Windows, Ferrium has to load the first page of some popups again.
        return
    for host, name in (("b", "friend"), ("shop", "cleaned")):
        app.go(url("a", "host", popup=url(host, name, talk=1, utm=1)))
        wait_title("host")
        app.click_page()
        wait_title(name)
        wait_for("the popup could not reach its opener", lambda: seen("a", f"/heard?{name}"))
        wait_for("the opener could not reach the popup", lambda: seen(host, "/heard?answer"))
        app.press("close tab")
        wait_title("host")
    check_no("shop", "utm")
    for host in ("b", "shop"):
        sent.clear()
        app.go(url("a", "form", form=url(host, "sent", utm=1), target="_blank"))
        wait_title("form")
        app.click_page()
        wait_title("sent")
        check([request[1] for request in seen(host, "/sent")] == ["POST"], "the form was not sent once")
        check(sent == [b"field=kept"], f"the form sent {sent}")
        app.press("close tab")
        wait_title("form")
    # WebView2 would load the first page without asking.
    for trap in ({"popup": url("bad", "popup")}, {"link": url("bad", "link"), "target": "_blank"}):
        app.go(url("a", "trap", **trap))
        wait_title("trap")
        app.click_page()
        wait_title("Page blocked")
        check_no("bad")
        app.press("close tab")
        wait_title("trap")


def test_leaves_frames_and_forms_alone():
    inner = url("b", "inner", link=url("shop", "framed", utm=1))
    app.go(url("a", "outer", frame=inner))
    wait_title("outer")
    app.click_page()
    wait_for("the link in the frame did not open", lambda: seen("shop", "/framed"))
    time.sleep(1)
    check(app.title().startswith("outer"), "the link in the frame replaced the page")
    app.go(url("a", "form", form=url("shop", "sent", utm=1)))
    wait_title("form")
    app.click_page()
    wait_title("sent")
    check(seen("shop", "/sent")[0][1] == "POST", "the form was not sent")


def test_runs_scripts_on_the_page_of_a_link():
    app.go(url("a", "from", link=url("b", "to")))
    wait_title("from probe=true")
    app.click_page()
    wait_title("to probe=true plain=none")
    app.press("back")
    wait_title("from")


def open_tabs(*names):
    """Opens pages with these names in the only tabs."""
    app.start_anew()
    app.go(url("a", names[0]))
    wait_title(names[0])
    for name in names[1:]:
        app.press("new tab")
        wait_title("New tab")
        app.go(url("a", name))
        wait_title(name)


def check_tabs(*names):
    for key, name in zip(("first tab", "second tab", "last tab"), names, strict=True):
        app.press(key)
        wait_title(name)


def test_moves_tabs():
    open_tabs("red", "green", "blue")
    app.press("move left")
    time.sleep(0.5)
    check(app.title().startswith("blue"), "moving a tab switched to another one")
    check_tabs("red", "blue", "green")
    # There is no place after the last one.
    app.press("move right")
    app.drag_tab(0, 2)
    wait_title("red")
    check_tabs("blue", "green", "red")
    app.drag_tab(1, 0)
    wait_title("green")
    check_tabs("green", "blue", "red")
    app.stop()
    requests.clear()
    app.start()
    # Until the page loads, its title comes from the last time, and Ferrium may miss the keys.
    wait_for("the page did not load again", lambda: seen("a", "/red"))
    wait_title("red")
    app.focus()
    time.sleep(0.5)
    check_tabs("green", "blue", "red")


def test_duplicates_a_tab():
    open_tabs("red", "green")
    app.press("first tab")
    wait_title("red")
    requests.clear()
    app.press("duplicate")
    wait_for("the page did not load once more", lambda: seen("a", "/red"))
    wait_title("red")
    check_tabs("red", "red", "green")


def test_closes_tabs_with_the_menu():
    open_tabs("red", "green", "blue")
    app.press("second tab")
    wait_title("green")
    app.choose_in_tab_menu(1, "Close tabs to the right")
    check_tabs("red", "green", "green")
    app.press("reopen")
    wait_title("blue")
    # The active tab goes, too.
    app.choose_in_tab_menu(1, "Close other tabs")
    wait_title("green")
    check_tabs("green", "green", "green")
    app.press("reopen")
    wait_title("red")
    app.press("reopen")
    wait_title("blue")
    check_tabs("red", "green", "blue")


def test_ignores_the_menu_of_a_tab_that_is_gone():
    open_tabs("red", "green")
    app.go(url("a", "opener", link=url("a", "brief", close=5000), target="_blank"))
    wait_title("opener")
    app.click_page()
    wait_title("brief")
    app.choose_in_tab_menu(2, "Close other tabs", wait=5)
    wait_title("opener")
    check_tabs("red", "opener", "opener")


def test_pins_a_tab():
    open_tabs("red", "green", "blue")
    app.choose_in_tab_menu(1, "Pin tab")
    check_tabs("green", "red", "blue")
    # Nothing gets in front of it.
    app.press("move left")
    app.press("move left")
    time.sleep(0.5)
    check_tabs("green", "blue", "red")
    app.choose_in_tab_menu(1, "Close other tabs", pinned=1)
    check_tabs("green", "blue", "blue")
    app.press_control("restore tabs")
    wait_for("the setting was not saved", lambda: '"restore_tabs": false' in saved("settings.json"))
    app.stop()
    app.start()
    wait_title("New tab")
    app.press("first tab")
    wait_title("green")
    app.press("last tab")
    wait_title("New tab")
    app.choose_in_tab_menu(0, "Unpin tab", pinned=1)
    wait_for("the tab is still pinned", lambda: '"pinned"' not in saved("session.json"))
    app.start_anew()


def test_mutes_a_tab():
    app.start_anew()
    app.go(url("a", "song", tone=1))
    wait_title("song")
    app.click_page()
    wait_title("playing")
    playing = wait_for("the tab does not show that it plays sound", app.sound)
    app.press("mute")
    wait_for("the tab does not show that it is muted", lambda: app.sound() not in (b"", playing))
    # The button also works while another tab is active, and does not switch to its own.
    app.press("new tab")
    wait_title("New tab")
    app.click(*app.speaker())
    time.sleep(1)
    check(app.title().startswith("New tab"), "the button switched to its tab")
    # Also moves the mouse away from the button, which looks different below it.
    x, y = app.speaker()
    app.click(x - 100, y)
    wait_title("playing")
    wait_for("the button did not unmute the tab", lambda: app.sound() == playing)
    app.click_page()
    wait_title("silent")
    wait_for("the button stayed after the sound", lambda: not app.sound())


def test_switches_to_an_open_tab():
    open_tabs("red", "green", "blue")
    app.go("green", suggestion=True)
    wait_title("green")
    check_tabs("red", "green", "blue")
    # A new tab goes when the user leaves it like this.
    app.press("new tab")
    wait_title("New tab")
    app.go("red", suggestion=True)
    wait_title("red")
    check_tabs("red", "green", "blue")
    pages = [request[2] for request in seen("a") if request[2] in ("/home", "/red", "/green", "/blue")]
    check(sorted(pages) == ["/blue", "/green", "/home", "/red"], f"a page was loaded again: {pages}")


def saved(name):
    """What a file in the profile contains."""
    file = app.profile / name
    if not file.exists():
        return ""
    return read_shared(file) if WINDOWS else file.read_text()


def test_searches_with_the_chosen_engine():
    app.start_anew()
    app.press("settings")
    time.sleep(1)
    # The chosen engine has the keyboard. This chooses the next one.
    app.arrow_down()
    wait_for("the search engine was not saved", lambda: '"bing"' in saved("settings.json"))
    app.go("ferret")
    # Ferrium saves the address before the site answers.
    wait_for("the search went elsewhere", lambda: "https://www.bing.com/search?q=ferret" in saved("session.json"))


def check_kept(name, before):
    """Checks that the site had what the page `before` kept when the page `name` opened, or nothing."""
    stored = wait_for(f"the page {name!r} did not tell what it had kept",
                      lambda: seen("a", f"/stored?by={name}&"))
    cookie = seen("a", f"/{name}?")[0][4]
    check(stored[0][2] == f"/stored?by={name}&had={before or 'undefined'}", f"the site had {stored[0][2]!r}")
    check(cookie == (f"kept={before}" if before else ""), f"the site had the cookie {cookie!r}")
    requests.clear()


def visit_site_that_keeps(name, before):
    """Opens a page that keeps a cookie and other data, and checks what the site still had."""
    app.go(url("a", name, keep=1))
    wait_title(name)
    check_kept(name, before)


def test_forgets_private_windows():
    app.start_anew()
    # On macOS, the site may still have something from another run of this test.
    app.go(url("a", "public", keep=1))
    wait_for("the page did not tell what it had kept", lambda: seen("a", "/stored?by=public&"))
    wait_title("public")
    requests.clear()
    # WebKit saves what a page keeps a moment later.
    time.sleep(1)
    app.stop()
    app.start("--private", url("a", "hidden"))
    wait_title("hidden")
    check(app.title().endswith(" - Private - Ferrium"), "the window does not look private")
    visit_site_that_keeps("secret", None)
    # The tabs of the window share what sites keep.
    app.press("new tab")
    wait_title("New tab - Private")
    visit_site_that_keeps("private", "secret")
    app.press("close tab")
    wait_title("secret")
    app.press("close tab")
    wait_for("closing the last tab did not end Ferrium", lambda: app.process.poll() is not None)
    app.start()
    wait_title("public")
    # The page from the last time has opened once more.
    check_kept("public", "public")
    visit_site_that_keeps("again", "public")
    app.stop()
    # Without a page, the toolbar might not be ready for the keys yet.
    app.start("--private", url("a", "hidden"))
    wait_title("hidden")
    visit_site_that_keeps("later", None)
    # Two private windows know nothing of each other.
    other = subprocess.Popen([app.binary, "--private", url("a", "other", keep=1)], env=app.environment())
    try:
        check_kept("other", None)
    finally:
        close_window(other.pid) if WINDOWS else other.terminate()
        other.wait(20)
    app.stop()
    names = [url("a", name) for name in ("public", "again", "hidden", "secret", "private", "later", "other")]
    known = [name for name in names if name in saved("history.jsonl") + saved("session.json")]
    check(known == names[:2], f"Ferrium remembers {known}")
    app.start()


def test_deletes_what_sites_keep():
    app.start_anew()
    # On macOS, the site may still have something from another test.
    app.go(url("a", "first", keep=1))
    wait_for("the page did not tell what it had kept", lambda: seen("a", "/stored?by=first&"))
    wait_title("first")
    requests.clear()
    # The button asks before it does anything.
    app.press_control("delete site data")
    visit_site_that_keeps("second", "first")
    app.press_control("delete site data", times=2)
    time.sleep(2)
    visit_site_that_keeps("third", None)


def test_starts_without_the_last_tabs():
    open_tabs("red", "green")
    app.press_control("restore tabs")
    wait_for("the setting was not saved", lambda: '"restore_tabs": false' in saved("settings.json"))
    app.stop()
    app.start()
    wait_title("New tab")
    app.press("first tab")
    time.sleep(0.5)
    check(app.title().startswith("New tab"), "a tab of the last time came back")
    app.start_anew()


def test_opens_the_window_where_it_was():
    app.start_anew()
    app.place(90, 70, 900, 620)
    wait_for("the window did not move", lambda: app.bounds() == [90, 70, 900, 620])
    wait_for("the place was not saved", lambda: "[900.0,620.0]" in saved("window.json") or MAC)
    time.sleep(1.5)
    app.stop()
    app.start()
    wait_title("home")
    wait_for("the window is somewhere else", lambda: app.bounds() == [90, 70, 900, 620])
    app.start_anew()


def test_survives_crashed_pages():
    if MAC:
        # The processes of WebKit do not belong to Ferrium there.
        return
    app.go(url("a", "fragile"))
    wait_title("fragile")
    processes = wait_for("there are no processes of pages", app.processes_of_pages)
    for process in processes:
        # On Windows, every signal ends the process at once.
        os.kill(process, signal.SIGTERM if WINDOWS else signal.SIGKILL)
    if WINDOWS:
        # WebView2 shows its own error, and the title stays. Only the toolbar gets a new process by itself.
        wait_for("the toolbar did not come back", lambda: set(app.processes_of_pages()) - set(processes))
        requests.clear()
    else:
        wait_title(f"a.{DOMAIN}")
    time.sleep(1)
    check(f'"a.{DOMAIN}"' not in saved("history.jsonl"), "the history has the title of the error")
    app.press("reload")
    if WINDOWS:
        wait_for("the page did not load again", lambda: seen("a", "/fragile"))
    wait_title("fragile")
    # The toolbar was gone, too.
    time.sleep(1)
    app.go(url("a", "after"))
    wait_title("after")


def test_opens_links_of_other_programs_in_a_tab():
    open_tabs("red", "green")
    link = url("a", "linked")
    if MAC:
        command = ["open", "-a", str(Path(app.binary).parent.parent.parent), link]
    else:
        command = [app.binary, link]
    process = subprocess.run(command, env=app.environment(), timeout=30)
    check(process.returncode == 0, "the second Ferrium failed")
    wait_title("linked")
    app.press("first tab")
    wait_title("red")
    app.press("last tab")
    wait_title("linked")


def test_renames_a_bookmark():
    app.start_anew()
    app.go(url("a", "dull"))
    wait_title("dull")
    app.press("bookmark")
    wait_for("the bookmark was not saved", lambda: '"dull probe' in saved("bookmarks.json"))
    app.press("bookmarks")
    time.sleep(1)
    left, top, width, _ = app.bounds()
    # The button is next to the one that removes the first bookmark.
    right = left + width - max(24, (width - 800) // 2)
    app.click(right - 48, top + TITLE_BAR + 170)
    time.sleep(0.5)
    app.script('keystroke "Great"') if MAC else app.type("Great")
    time.sleep(0.3)
    app.screenshot("rename")
    app.script("key code 36") if MAC else app.key("Return")
    wait_for("the bookmark has its old title", lambda: '"title": "Great"' in saved("bookmarks.json"))
    app.press("bookmarks")


def test_shows_a_bookmarks_bar():
    app.start_anew()

    def click_first_bookmark():
        left, top, *_ = app.bounds()
        app.click(left + 40, top + TITLE_BAR + TOOLBAR + 15)

    app.go(url("a", "kept"))
    wait_title("kept")
    app.press("bookmark")
    wait_for("the bookmark was not saved", lambda: '"kept probe' in saved("bookmarks.json"))
    app.press("bookmarks bar")
    wait_for("the setting was not saved", lambda: '"bookmarks_bar": true' in saved("settings.json"))
    app.go(url("a", "links", link=url("a", "target")))
    wait_title("links")
    app.screenshot("bookmarks_bar")
    # The page is below the bar. Its link begins at once.
    left, top, *_ = app.bounds()
    app.click(left + 200, top + TITLE_BAR + TOOLBAR + 34 + 8)
    wait_title("target")
    click_first_bookmark()
    wait_title("kept")
    app.go(url("a", "other"))
    wait_title("other")
    app.stop()
    app.start()
    wait_title("other")
    app.focus()
    time.sleep(1)
    click_first_bookmark()
    wait_title("kept")
    app.go(url("a", "links", link=url("a", "target")))
    wait_title("links")
    app.press("bookmarks bar")
    wait_for("the setting was not saved", lambda: '"bookmarks_bar": false' in saved("settings.json"))
    time.sleep(0.5)
    # The place of the bar belongs to the page again.
    click_first_bookmark()
    wait_title("target")
    app.start_anew()


def clear_history(period):
    """Clears a part of the history: 0 for the last hour, 1 for the last day and 2 for everything."""
    app.press("history")
    time.sleep(1)
    left, top, width, _ = app.bounds()
    # On macOS, the button is next to the one that closes the list, and "Everything" is in the line below.
    x, y = left + width - max(24, (width - 800) // 2) - 44 - 40, top + TITLE_BAR + TOOLBAR + 36
    if MAC:
        # The keyboard only goes to text fields there, until the first choice gets it.
        app.click(x, y)
    else:
        app.key("shift+Tab")
        time.sleep(0.2)
        app.key("space")
    time.sleep(0.5)
    app.screenshot("clear_history")
    if MAC and period == 2:
        app.click(x, y + 44)
    else:
        for _ in range(period):
            app.key("Tab")
            time.sleep(0.2)
        app.script("key code 49") if MAC else app.key("space")
    time.sleep(0.5)
    app.press("history")


def test_clears_the_last_hour():
    app.start_anew()
    app.stop()
    # The oldest visit is first in this file.
    file = app.profile / "history.jsonl"
    old = {"url": "https://old.test/", "title": "Old", "time": int(time.time()) - 7200, "visits": 1}
    file.write_text(json.dumps(old) + "\n" + saved("history.jsonl"))
    app.start()
    wait_title("home")
    app.focus()
    wait_for("the visit was not saved", lambda: url("a", "home") in saved("history.jsonl"))
    clear_history(0)
    wait_for("the last visit is still there", lambda: url("a", "home") not in saved("history.jsonl"))
    check("https://old.test/" in saved("history.jsonl"), "an older visit is gone, too")
    clear_history(2)
    wait_for("the old visit is still there", lambda: "https://old.test/" not in saved("history.jsonl"))


def widths_of(name):
    """How wide the page has been, from the first time that it told to the last."""
    told = [parse_qs(urlparse(request[2]).query) for request in requests if f"/width?of={name}&" in request[2]]
    return [int(query["is"][0]) for query in sorted(told, key=lambda query: float(query["at"][0]))]


def width_of(name):
    """How wide the page was when it told that last."""
    return (widths_of(name) or [0])[-1]


def test_keeps_the_size_of_each_site():
    app.start_anew()
    app.go(url("a", "normal", size=1))
    full = wait_for("the page did not tell its width", lambda: width_of("normal"))
    wait_title("normal")
    large = range(int(full / 1.25) - 3, int(full / 1.25) + 4)
    app.press("zoom in")
    app.press("zoom in")
    wait_for("the page did not get larger", lambda: width_of("normal") in large)
    app.screenshot("zoom")
    app.go(url("b", "other", size=1))
    wait_for("another site got larger, too", lambda: abs(width_of("other") - full) < 3)
    wait_title("other")
    app.go(url("a", "next", size=1))
    wait_for("the next page has another size", lambda: width_of("next") in large)
    wait_title("next")
    app.stop()
    requests.clear()
    app.start()
    wait_for("Ferrium forgot the size", lambda: width_of("next") in large)
    wait_title("next")
    app.focus()
    app.press("zoom reset")
    wait_for("the page did not get its normal size back", lambda: abs(width_of("next") - full) < 3)
    check(f"a.{DOMAIN}" not in saved("zoom.json"), "the normal size was saved")


def levels():
    """The size of each site that does not have the normal one."""
    return json.loads(saved("zoom.json") or "{}")


def check_size(name, host, full):
    """Checks that the page has the size that Ferrium keeps for its site, also a little later."""
    for _ in range(2):
        try:
            wait_for("", lambda: abs(width_of(name) - full / levels().get(f"{host}.{DOMAIN}", 1)) < 4)
        except AssertionError:
            check(False, f"the page {name!r} is {width_of(name)} wide, not {full} at the size in {levels()}")
        time.sleep(0.7)


def test_keeps_the_size_chosen_with_the_mouse_wheel():
    if not WINDOWS:
        # Only WebView2 zooms with the mouse wheel by itself.
        return
    app.start_anew()
    app.go(url("a", "normal", size=1))
    full = wait_for("the page did not tell its width", lambda: width_of("normal"))
    wait_title("normal")
    app.zoom_with_wheel(3)
    wait_for("the size was not saved", lambda: levels().get(f"a.{DOMAIN}", 1) > 1.2)
    check_size("normal", "a", full)
    large = levels()
    app.go(url("a", "links", size=1, link=url("a", "same", size=1, link=url("b", "other", size=1))))
    wait_title("links")
    check_size("links", "a", full)
    app.click_page()
    wait_title("same")
    check_size("same", "a", full)
    app.click_page()
    wait_title("other")
    check_size("other", "b", full)
    for key, name, host in (("back", "same", "a"), ("forward", "other", "b"), ("back", "same", "a"),
                            ("reload", "same", "a")):
        requests.clear()
        app.press(key)
        wait_title(name)
        check_size(name, host, full)
    check(levels() == large, f"the sizes changed from {large} to {levels()}")


def test_follows_a_fast_mouse_wheel():
    if not WINDOWS:
        # Only WebView2 zooms with the mouse wheel by itself.
        return
    app.start_anew()
    app.go(url("a", "normal", size=1))
    full = wait_for("the page did not tell its width", lambda: width_of("normal"))
    wait_title("normal")
    for steps in (6, -6) * 3:
        requests.clear()
        app.zoom_with_wheel(steps, pause=0.01)
        time.sleep(1)
        check_size("normal", "a", full)
        widths = widths_of("normal")
        check(widths == sorted(widths, reverse=steps > 0), f"the size jumped back: {widths}")
        check((levels().get(f"a.{DOMAIN}", 1) > 1.4) == (steps > 0), f"the wheel led to {levels()}")


def test_takes_the_mouse_wheel_while_a_page_loads():
    if not WINDOWS:
        # Only WebView2 zooms with the mouse wheel by itself.
        return
    app.start_anew()
    app.go(url("a", "normal", size=1))
    full = wait_for("the page did not tell its width", lambda: width_of("normal"))
    wait_title("normal")
    for _ in range(4):
        app.press("zoom in")
    check_size("normal", "a", full)
    # The page is there, but still loads a picture.
    for host in ("a", "b"):
        before = levels()
        app.go(url(host, f"slow{host}", size=1, wait=4))
        wait_for("the page did not open", lambda: width_of(f"slow{host}"))
        time.sleep(1)
        app.zoom_with_wheel(-2 if host == "a" else 2)
        wait_title(f"slow{host}")
        check_size(f"slow{host}", host, full)
        after = levels()
        changed = {site for site in before.keys() | after.keys() if before.get(site) != after.get(site)}
        check(changed == {f"{host}.{DOMAIN}"}, f"the sizes changed from {before} to {after}")

    # The page before is still there.
    before = levels()
    app.go(url("a", "late", size=1, late=3))
    time.sleep(1)
    app.zoom_with_wheel(2)
    wait_title("late")
    check_size("late", "a", full)
    after = levels()
    check(after.get(f"a.{DOMAIN}") == before.get(f"a.{DOMAIN}"), f"the sizes changed from {before} to {after}")
    check(after[f"b.{DOMAIN}"] > before[f"b.{DOMAIN}"], f"the size of the page before was lost: {before}, {after}")
    app.go(url("b", "last", size=1))
    wait_title("last")
    check_size("last", "b", full)
    app.press("zoom reset")
    wait_for("the normal size was saved", lambda: f"b.{DOMAIN}" not in levels())
    check_size("last", "b", full)
    app.start_anew()


def test_keeps_pages_running_after_alt():
    if not WINDOWS:
        # Only Windows looks for a menu when Alt is released, and pages would wait until that ends.
        return
    app.go(url("a", "clock", tick=1))
    wait_title("clock")
    app.click_page()
    app.key("alt")
    time.sleep(0.5)
    requests.clear()
    wait_for("the page stopped after Alt", lambda: len(seen("a", "/tick")) > 5, 5)
    # The menu of the window still opens.
    menu = lambda: user32.IsWindowVisible(wintypes.HWND(user32.FindWindowW("#32768", None)))
    app.key("alt+space")
    wait_for("the menu of the window did not open", menu)
    app.key("Escape")
    wait_for("the menu of the window did not close", lambda: not menu())
    # As in other programs, the first press only closes the menu, and Windows still waits for a key.
    app.key("Escape")
    time.sleep(0.5)
    requests.clear()
    wait_for("the page stopped after the menu", lambda: len(seen("a", "/tick")) > 5, 5)


def test_opens_a_maximized_window_again():
    if not WINDOWS:
        # The test has no window manager on Linux, and macOS has no keys for this.
        return
    maximized = lambda: user32.IsZoomed(wintypes.HWND(app.window()))
    app.start_anew()
    app.place(90, 70, 900, 620)
    wait_for("the place was not saved", lambda: "[900.0,620.0]" in saved("window.json"))
    app.key("super+Up")
    # Its size follows a moment later.
    wait_for("the window is not maximized", lambda: maximized() and app.bounds() != [90, 70, 900, 620])
    whole = app.bounds()
    time.sleep(1.5)
    for _ in range(2):
        app.stop()
        app.start()
        wait_title("home")
        check(maximized(), "the window is not maximized anymore")
        check(app.bounds() == whole, f"the window is at {app.bounds()}, not {whole}")
    for _ in range(3):
        # Windows sometimes misses this key. Once more would minimize the window.
        if maximized():
            app.key("super+Down")
            time.sleep(2)
    wait_for("the window is somewhere else", lambda: app.bounds() == [90, 70, 900, 620])
    # Ferrium learns the new place and that the window is maximized before it saves either.
    app.place(120, 90, 800, 600)
    time.sleep(0.4)
    user32.ShowWindow(wintypes.HWND(app.window()), 3)
    wait_for("the last place was not saved", lambda: '[800.0,600.0],"maximized":true' in saved("window.json"))
    user32.ShowWindow(wintypes.HWND(app.window()), 9)
    # The corner is on no screen.
    app.place(-60, 90, 800, 600)
    wait_for("the place was not saved", lambda: '"maximized":false' in saved("window.json"))
    app.stop()
    app.start()
    wait_title("home")
    wait_for("the window left the edge", lambda: app.bounds() == [-60, 90, 800, 600])
    app.start_anew()


def test_tells_which_site_is_in_fullscreen():
    if not WINDOWS:
        # The test has no window manager on Linux, and WebKit does this alone on macOS.
        return
    app.go(url("a", "video", fullscreen=1))
    wait_title("video")
    before = app.bounds()
    app.click_page()
    screen = [0, 0, *(round(user32.GetSystemMetrics(side) / app.scale()) for side in (0, 1))]
    wait_for("the page is not in fullscreen", lambda: app.bounds() == screen)
    app.move_mouse(200, 500)
    # The button fills the top of the page, below the note.
    noted = lambda: pixels_of_screen(20, 10, 1, 1) != pixels_of_screen(20, round(80 * app.scale()), 1, 1)
    wait_for("there is no note", noted, 2)
    app.screenshot("fullscreen")
    time.sleep(1)
    check(noted(), "the note went too early")
    wait_for("the note stayed", lambda: not noted(), 5)
    app.key("Escape")
    wait_for("the page is still in fullscreen", lambda: app.bounds() == before)
    # The toolbar is back, too.
    app.go(url("a", "after"))
    wait_title("after")


def test_downloads_files():
    app.go(url("a", "before"))
    wait_title("before")
    # No file of the user has this name.
    file = app.downloads / (f"{app.home.name}.bin" if WINDOWS else "test.bin")
    app.go(url("a", "file", name=file.name))
    try:
        wait_for("the file was not saved", lambda: file.exists() and file.read_bytes() == b"data")
        app.press("downloads")
        time.sleep(1)
        app.screenshot("downloads")
        app.press("downloads")
        wait_title("before")
    finally:
        if WINDOWS:
            file.unlink(missing_ok=True)


def test_downloads_files_from_a_new_tab():
    if not WINDOWS:
        # WebKit leaves an empty tab.
        return
    file = app.downloads / f"{app.home.name}-tab.bin"
    app.go(url("a", "opener", link=url("a", "file", name=file.name), target="_blank"))
    wait_title("opener")
    app.click_page()
    try:
        wait_for("the file was not saved", lambda: file.exists() and file.read_bytes() == b"data")
        wait_title("opener")
        app.go(url("a", "after"))
        wait_title("after")
    finally:
        file.unlink(missing_ok=True)


def test_asks_before_it_keeps_a_program():
    if not WINDOWS:
        # Windows is the only one that runs a file because of its name.
        return
    for kept, target in ((True, "_self"), (True, "_blank"), (False, "_self")):
        file = app.downloads / f"{app.home.name}{target}{kept}.exe"
        app.go(url("a", "program", link=url("a", "file", name=file.name), target=target))
        wait_title("program")
        app.click_page()
        time.sleep(7)
        app.screenshot("program")
        try:
            check(not file.exists(), "the program was kept without asking")
            # The list is open. The buttons are at the end of its first line.
            left, top, width, _ = app.bounds()
            right = left + width - max(24, (width - 800) // 2)
            app.click(right - (62 if kept else 16), top + TITLE_BAR + 170)
            if kept:
                wait_for("the program was not saved", lambda: file.exists() and file.read_bytes() == b"data")
                # WebView2 marks the file a moment later.
                mark = Path(f"{file}:Zone.Identifier")
                wait_for("Windows will not check the program", lambda: mark.exists() and "ZoneId=3" in mark.read_text())
            else:
                time.sleep(3)
                check(not file.exists(), "the program was kept")
            app.press("downloads")
        finally:
            file.unlink(missing_ok=True)


def test_opens_a_private_window():
    app.start_anew()
    app.press("private window")
    if WINDOWS:
        child = lambda: children(app.process.pid, "--private")
    else:
        child = lambda: output("pgrep", "-P", str(app.process.pid), "-f", "--", "--private")
    window = int(wait_for("no private window opened", child, 30))
    try:
        if MAC:
            title = lambda: output("osascript", "-e", 'tell application "System Events" to get name of window 1 of '
                                   f"(first process whose unix id is {window})")
        elif WINDOWS:
            title = lambda: text_of(window_of(window))
        else:
            title = lambda: output("xdotool", "search", "--name", "Private - Ferrium$", "getwindowname")
        wait_for("the private window has no title", lambda: title() == "New tab - Private - Ferrium", 60)
    finally:
        close_window(window) if WINDOWS else os.kill(window, signal.SIGTERM)
        wait_for("the private window did not close", lambda: not child())
        app.focus()


def test_keeps_the_notice_after_a_restart():
    app.go(url("bad", "x"))
    wait_title("Page blocked")
    app.stop()
    app.start()
    wait_title("Page blocked", 60)
    check_no("bad")


def main():
    names = sys.argv[2:]
    tests = {name[5:]: test for name, test in globals().items() if name.startswith("test_")}
    failed = []
    server = ThreadingHTTPServer(("127.0.0.1", PORT), Server)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    try:
        app.start_anew()
        for name in names or tests:
            requests.clear()
            start = time.monotonic()
            try:
                tests[name]()
                print(f"ok      {name} ({time.monotonic() - start:.0f} s)", flush=True)
            except AssertionError as error:
                failed.append(name)
                print(f"FAILED  {name}: {error}", flush=True)
                app.screenshot(name)
                app.start_anew()
    finally:
        app.stop()
        if WINDOWS:
            wait_for("the profile is still in use", app.delete_profile, 30)
        shutil.rmtree(app.home, ignore_errors=True)
    print(f"{len(names or tests) - len(failed)} passed, {len(failed)} failed")
    sys.exit(bool(failed))


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    app = App(sys.argv[1])
    main()
