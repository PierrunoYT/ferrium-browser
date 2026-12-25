# Copyright (C) 2026 PierrunoYT
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

"""Uses Ferrium like a person, with real clicks and key presses, on macOS and Linux.

    python3 tests/app.py target/release/ferrium [name of a test ...]

Pages come from a server in this script, and so do the filter rules. macOS needs `cliclick`, and
`/etc/hosts` must send the hosts `a.test`, `b.test`, `ads.test`, `bad.test` and `shop.test` to 127.0.0.1.
Linux needs `xdotool`, and `import` from ImageMagick for screenshots. Without a desktop, start this with
`dbus-run-session --`, or Ferrium waits about 30 seconds at every start. Failed tests leave a screenshot in
`target/app-test`.
"""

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
# WebKitGTK sends all hosts below `localhost` to this computer by itself.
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

# The page shows its state in its title, which is also the title of the window.
PAGE = """<!doctype html><meta charset="utf-8"><title>loading</title>
<style>body {{ margin: 0 }} a, iframe, button {{ display: block; width: 100%; height: 300px; border: 0 }}</style>
<script>const first = String(window.probe);</script>
{content}<div class="plain">ad</div><div class="banner">news</div>
<script>
addEventListener("load", () => {{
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


def url(host, path, **query):
    return f"http://{host}.{DOMAIN}:{PORT}/{path}" + (f"?{urlencode(query)}" if query else "")


class Server(BaseHTTPRequestHandler):
    def do_GET(self):
        host = self.headers["Host"].split(".")[0]
        address = urlparse(self.path)
        query = {name: values[0] for name, values in parse_qs(address.query).items()}
        requests.append((host, self.command, self.path, self.headers.get("Referer", ""), self.headers.get("Cookie", "")))
        name = address.path.strip("/")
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
            content += (f'<form method="post" action="{query["form"].replace("&", "&amp;")}">'
                        '<input type="hidden" name="field" value="kept"><button>send</button></form>')
        if "keep" in query:
            # Tells what the site has kept from the visit before, and by which page.
            content += (f'<script>fetch("stored?by={name}&had=" + localStorage.kept);'
                        f'localStorage.kept = "{name}";</script>')
        if "close" in query:
            content += f'<script>setTimeout(() => window.close(), {query["close"]});</script>'
        if "size" in query:
            # A page gets narrower when its content gets larger.
            content += (f'<script>const tell = () => fetch("width?of={name}&is=" + innerWidth);'
                        'tell(); addEventListener("resize", tell);</script>')
        if "tone" in query:
            content += f"<button onclick='{TONE}'>play</button>"
        for number in range(int(query.get("ads", 0))):
            content += f'<script src="{url("ads", f"{number}.js")}"></script>'
        kind = "text/html"
        body = PAGE.format(name=name, content=content)
        if name.endswith(".js"):
            kind, body = "text/javascript", "window.loaded = (window.loaded ?? 0) + 1;"
        body = body.encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(body)))
        if "keep" in query:
            self.send_header("Set-Cookie", f"kept={name}; Max-Age=86400")
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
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
    focus = "" if MAC else f"; window {output('xdotool', 'getwindowfocus')} has the keyboard, not {app.window()}"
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
        if not MAC:
            # Keeps the test out of the downloads of the user.
            (self.home / "config").mkdir()
            (self.home / "config/user-dirs.dirs").write_text(f'XDG_DOWNLOAD_DIR="{self.downloads}"\n')

    def script(self, text):
        return output("osascript", "-e", 'tell application "System Events" to tell (first process whose '
                      f"unix id is {self.process.pid})\n{text}\nend tell")

    def window(self):
        return output("xdotool", "search", "--onlyvisible", "--name", "Ferrium$").split("\n")[-1]

    def environment(self):
        # On macOS, this only moves the profile. WebKit keeps its data apart from the installed app itself.
        folders = ({"HOME": self.home} if MAC
                   else {"XDG_DATA_HOME": self.home / "data", "XDG_CONFIG_HOME": self.home / "config"})
        return {**os.environ, **{name: str(folder) for name, folder in folders.items()}}

    def start(self, *addresses):
        self.process = subprocess.Popen([self.binary, *addresses], env=self.environment())
        wait_for("the window did not open", self.title, 90)
        self.focus()

    def focus(self):
        if MAC:
            self.script("set frontmost to true")
        else:
            output("xdotool", "windowfocus", "--sync", self.window())

    def start_anew(self):
        self.stop()
        shutil.rmtree(self.profile, ignore_errors=True)
        (self.profile / "lists").mkdir(parents=True)
        for name in LISTS:
            text = RULES if name == LISTS[0] else "! Title: Empty\n"
            (self.profile / "lists" / f"{name}.txt").write_text(text)
        # As if Ferrium had just asked for the latest version.
        (self.profile / "latest-version.txt").write_text("0.0.1")
        self.start(url("a", "home"))
        compiled = self.profile / "lists.compiled"
        wait_for("the rules were not compiled", lambda: compiled.exists() and "hiding" in compiled.read_text(), 60)
        wait_title("home")

    def stop(self):
        if self.process and self.process.poll() is None:
            # Ferrium also saves its tabs while it runs.
            self.press("quit") if MAC else self.process.terminate()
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
        return output("xdotool", "getwindowname", window) if window else ""

    def press(self, action):
        if not MAC and not output("xdotool", "getwindowfocus"):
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
                   "bookmarks": 'keystroke "b"'}[action]
            held = ("{control down, shift down}" if action.startswith("move")
                    else "{command down, shift down}" if action in ("private window", "duplicate", "reopen")
                    else "{command down, option down}" if action in ("downloads", "bookmarks")
                    else "control down" if action == "mute" else "command down")
            self.script(f"{key} using {held}")
        else:
            output("xdotool", "key", {"address": "ctrl+l", "back": "alt+Left", "forward": "alt+Right",
                                      "reload": "F5", "close tab": "ctrl+w", "new tab": "ctrl+t",
                                      "first tab": "ctrl+1", "second tab": "ctrl+2", "last tab": "ctrl+9",
                                      "settings": "ctrl+comma", "move left": "ctrl+shift+Prior", "move right": "ctrl+shift+Next",
                                      "mute": "ctrl+m", "private window": "ctrl+shift+n",
                                      "downloads": "ctrl+j", "duplicate": "ctrl+shift+k",
                                      "reopen": "ctrl+shift+t", "zoom in": "ctrl+equal",
                                      "zoom reset": "ctrl+0", "bookmark": "ctrl+d",
                                      "bookmarks": "ctrl+shift+o"}[action])

    def arrow_down(self):
        self.script("key code 125") if MAC else output("xdotool", "key", "Down")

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
            output("xdotool", "key", "Tab")
            time.sleep(0.2)
        for _ in range(times):
            self.click(left + 68, top + y) if MAC else output("xdotool", "key", "space")
            time.sleep(0.5)
        self.screenshot(name.replace(" ", "_"))

    def go(self, address, suggestion=False):
        """Opens an address, or the first suggestion for it."""
        self.press("address")
        time.sleep(0.5)
        self.script(f'keystroke "{address}"') if MAC else output("xdotool", "type", "--delay", "5", address)
        if suggestion:
            time.sleep(1)
            self.arrow_down()
        time.sleep(0.3)
        self.script("key code 36") if MAC else output("xdotool", "key", "Return")

    def bounds(self):
        if MAC:
            numbers = self.script("get {position, size} of window 1").split(",")
        else:
            lines = output("xdotool", "getwindowgeometry", "--shell", self.window()).split("\n")
            values = dict(line.split("=") for line in lines)
            numbers = [values[name] for name in ("X", "Y", "WIDTH", "HEIGHT")]
        return [int(number) for number in numbers]

    def place(self, x, y, width, height):
        """Moves the window and changes its size."""
        if MAC:
            self.script(f"set position of window 1 to {{{x}, {y}}}\nset size of window 1 to {{{width}, {height}}}")
        else:
            window = self.window()
            output("xdotool", "windowmove", window, str(x), str(y), "windowsize", window, str(width), str(height))

    def processes_of_pages(self):
        """The processes of WebKitGTK that show the toolbar and the pages."""
        lines = [line.split(None, 2) for line in output("ps", "-eo", "pid=,ppid=,args=").split("\n")]
        family = {str(self.process.pid)}
        # A parent can come after its children.
        for _ in range(10):
            family |= {pid for pid, parent, _ in lines if parent in family}
        return [int(pid) for pid, _, program in lines
                if pid in family and program.split()[0].endswith("/WebKitWebProcess")]

    def click(self, x, y):
        if MAC:
            output("cliclick", f"m:{x},{y}", "w:300", f"c:{x},{y}")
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
        else:
            output("xdotool", "mousemove", str(x), str(y), "sleep", "0.3", "click", "3")
        time.sleep(1)
        self.screenshot("tab_menu")
        time.sleep(wait)
        if MAC:
            self.script(f'keystroke "{name}"')
        else:
            # GTK has no search by name in menus.
            for _ in range(TAB_MENU.index(name.replace("Unpin", "Pin")) + 1):
                output("xdotool", "key", "Down")
                time.sleep(0.1)
        time.sleep(0.3)
        self.script("key code 36") if MAC else output("xdotool", "key", "Return")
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
        else:
            command = ["import", "-window", "root", "-crop", f"{size}x{size}+{x}+{y}", "-depth", "8", "rgb:-"]
            pixels, depth = subprocess.run(command, capture_output=True, check=True).stdout, 3
        assert pixels, "there is no picture of the button"
        # Nothing but the color of the tab.
        return b"" if pixels == pixels[:depth] * (len(pixels) // depth) else pixels

    def screenshot(self, name):
        SHOTS.mkdir(parents=True, exist_ok=True)
        file = str(SHOTS / f"{name}.png")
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
    app.press("back")
    wait_title("one")
    app.press("forward")
    wait_title("two")
    app.press("back")
    wait_title("one")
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
    return file.read_text() if file.exists() else ""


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
        other.terminate()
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
        os.kill(process, signal.SIGKILL)
    wait_title(f"a.{DOMAIN}")
    time.sleep(1)
    check(f'"a.{DOMAIN}"' not in saved("history.jsonl"), "the history has the title of the error")
    app.press("reload")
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
    app.script('keystroke "Great"') if MAC else output("xdotool", "type", "--delay", "5", "Great")
    time.sleep(0.3)
    app.screenshot("rename")
    app.script("key code 36") if MAC else output("xdotool", "key", "Return")
    wait_for("the bookmark has its old title", lambda: '"title": "Great"' in saved("bookmarks.json"))
    app.press("bookmarks")


def width_of(name):
    """How wide the page was when it told that last."""
    told = seen("a", f"/width?of={name}&") + seen("b", f"/width?of={name}&")
    return int(told[-1][2].split("=")[-1]) if told else 0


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


def test_downloads_files():
    app.go(url("a", "before"))
    wait_title("before")
    file = app.downloads / "test.bin"
    app.go(url("a", "file", name=file.name))
    wait_for("the file was not saved", lambda: file.exists() and file.read_bytes() == b"data")
    app.press("downloads")
    time.sleep(1)
    app.screenshot("downloads")
    app.press("downloads")
    wait_title("before")


def test_opens_a_private_window():
    app.start_anew()
    app.press("private window")
    child = ["pgrep", "-P", str(app.process.pid), "-f", "--", "--private"]
    window = int(wait_for("no private window opened", lambda: output(*child), 30))
    try:
        if MAC:
            title = lambda: output("osascript", "-e", 'tell application "System Events" to get name of window 1 of '
                                   f"(first process whose unix id is {window})")
        else:
            title = lambda: output("xdotool", "search", "--name", "Private - Ferrium$", "getwindowname")
        wait_for("the private window has no title", lambda: title() == "New tab - Private - Ferrium", 60)
    finally:
        os.kill(window, signal.SIGTERM)
        wait_for("the private window did not close", lambda: not output(*child))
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
        shutil.rmtree(app.home, ignore_errors=True)
    print(f"{len(names or tests) - len(failed)} passed, {len(failed)} failed")
    sys.exit(bool(failed))


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    app = App(sys.argv[1])
    main()
