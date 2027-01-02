# Copyright (C) 2026 PierrunoYT
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

"""Several, small, maximized and private windows, the mouse wheel, fullscreen and downloads."""

from .driver import *


def tabs_in(name):
    """The addresses in the file with the tabs of the main window, or in the archive."""
    kept = json.loads(saved(name) or "[]")
    return [tab["url"] for tab in (kept["tabs"] if isinstance(kept, dict) else kept)]


def open_link(address):
    """Opens an address while Alp runs, as another program does."""
    if MAC:
        output("open", "-a", str(Path(app.binary).parents[2]), address)
    else:
        subprocess.run([app.binary, address], env=app.environment(), timeout=30)


def test_opens_another_window():
    open_tabs("first")
    if WINDOWS or MAC:
        app.place(60, 60, 800, 500)
        time.sleep(0.5)
    left, top, *_ = app.bounds()
    # The other window opens next to where this one is by then.
    time.sleep(1.5)
    app.press("new window")
    with app.using(app.opened("--window")):
        wait_title("New tab")
        if WINDOWS:
            check(app.bounds()[:2] == [left + 32, top + 32], f"the window is at {app.bounds()}, not next to {left, top}")
        elif MAC:
            check(app.script("get frontmost") == "true", "the new window is not in front")
            check(app.bounds()[0] == left + 32, f"the window is at {app.bounds()}, not next to {left, top}")
        app.go(url("a", "second"))
        wait_title("second")
        app.screenshot("another_window")
        check(tabs_in("session.json") == [url("a", "first")], "the main window has the tab of the other one")
        app.close()
    check(tabs_in("archive.json") == [url("a", "second")], "the tab of the closed window is lost")
    wait_title("first")
    app.start_anew()


def test_shares_tabs_between_windows():
    app.start_anew()
    app.stop()
    (app.profile / "settings.json").write_text('{"share_windows":true,"check_version":false}')
    app.start()
    wait_title("home")
    app.press("new window")
    other = app.opened("--window")
    with app.using(other):
        wait_title("home")
        app.press("new tab")
        wait_title("New tab")
        app.go(url("a", "second"))
        wait_title("second")
        wait_for("the main window did not get the tab", lambda: url("a", "second") in tabs_in("session.json"))
        app.screenshot("linked_window")
        app.choose_in_tab_menu(1, "Pin tab")
        def pinned():
            return [tab["url"] for tab in json.loads(saved("session.json"))["tabs"] if tab.get("pinned")]
        wait_for("the main window did not pin the tab", lambda: pinned() == [url("a", "second")])
        app.choose_in_tab_menu(0, "Unpin tab", pinned=1)
        wait_for("the main window kept the pin", lambda: not pinned())
        app.press("move right")
        wait_for("the tab did not move back", lambda: tabs_in("session.json")[-1] == url("a", "second"))
    app.focus()
    wait_title("home")
    app.press("last tab")
    wait_title("second")
    app.press("move left")
    wait_for("the second tab did not move", lambda: tabs_in("session.json")[0] == url("a", "second"))
    with app.using(other):
        time.sleep(1)
        app.press("last tab")
        wait_title("home")
        app.press("close tab")
        wait_title("second")
        wait_for("the main window kept the closed tab", lambda: tabs_in("session.json") == [url("a", "second")])
        app.close()
    app.focus()
    wait_title("second")
    check(not tabs_in("archive.json"), "closing the linked window archived the shared tabs")
    app.stop()
    app.start()
    wait_title("second")
    app.start_anew()


def test_keeps_the_tabs_of_a_window_that_crashes():
    app.start_anew()
    app.press("new window")
    other = app.opened("--window")
    with app.using(other):
        wait_title("New tab")
        app.go(url("a", "second"))
        wait_title("second")
    other.kill()
    other.wait(15)
    check(not tabs_in("archive.json"), "the test did not kill the window in time")
    app.stop()
    app.start()
    wait_title("home")
    wait_for("the tab is lost", lambda: tabs_in("archive.json") == [url("a", "second")])
    app.start_anew()


def test_moves_tabs_between_windows():
    app.start_anew()
    app.stop()
    (app.profile / "shortcuts.json").write_text(json.dumps({"moveToMain": "Cmd+E" if MAC else "Ctrl+E"}))
    app.start()
    wait_title("home")
    app.focus()
    time.sleep(1)
    for name in ("two", "three"):
        app.press("new tab")
        wait_title("New tab")
        app.go(url("a", name, keep=1))
        wait_title(name)
    requests.clear()
    app.choose_in_tab_menu(1, "Move to a new window", menu=[
        *TAB_MENU[:TAB_MENU.index("Add to favorites")], "Move to a new window"])
    with app.using(app.opened("--window")):
        wait_title("two")
        app.screenshot("moved_tab")
        check("kept=" in seen("a", "/two")[-1][4], "the other window has other cookies")
        wait_for("the tab is still in the main window", lambda: len(tabs_in("session.json")) == 2)
        check(not any("/two" in tab for tab in tabs_in("session.json")), "another tab has gone")
        # It is the only one there, so the window closes.
        app.press("own")
        app.process.wait(30)
    wait_title("two")
    wait_for("the tab is not back", lambda: any("/two" in tab for tab in tabs_in("session.json")))
    check(not tabs_in("archive.json"), "the tab is in the archive, too")
    app.start_anew()


def test_brings_the_main_window_back():
    open_tabs("first")
    app.press("new window")
    other = app.opened("--window")
    with app.using(other):
        wait_title("New tab")
        app.go(url("a", "second"))
        wait_title("second")
    app.close()
    check(other.poll() is None, "the other window has closed, too")
    try:
        with app.using(other):
            app.press("new window")
            main = app.opened("--window")
        app.process = main
        wait_title("first", 60)
        app.focus()
        # A link of another program goes there, and not to the window that was in front last.
        with app.using(other):
            open_link(url("a", "link"))
            wait_for("the link did not open", lambda: seen("a", "/link"), 30)
            check(app.title().startswith("second"), "the link has opened in the other window")
        wait_title("link")
        wait_for("the link is not in the main window", lambda: url("a", "link") in tabs_in("session.json"))
        app.close()
        # Without a main window, a link brings it back.
        app.process = subprocess.Popen([app.binary, url("a", "last")], env=app.environment())
        wait_title("last", 60)
        expected = [url("a", name) for name in ("first", "link", "last")]
        wait_for("the tabs are not back", lambda: tabs_in("session.json") == expected)
    finally:
        with app.using(other):
            app.close()
    app.focus()
    app.start_anew()


def test_opens_links_of_other_programs_in_a_small_window():
    app.start_anew()
    app.stop()
    (app.profile / "settings.json").write_text('{"small_windows": true, "check_version": false}')
    app.start()
    wait_title("home")
    if MAC:
        # The system gives links to the app that runs, but the one that has started it belongs to the first window.
        time.sleep(2)
        open_link(url("a", "small", size=1))
        with app.using(app.opened("/small")):
            wait_title("small")
            check(app.script("get frontmost") == "true", "the small window is not in front")
            _, _, width, height = app.bounds()
            # A small screen has less room.
            check(width == 900 and height <= 680 + TITLE_BAR, f"the small window is {width} by {height}")
            left, top, *_ = app.bounds()
            app.screenshot("small_window")
            app.click(left + width - 100, top + TITLE_BAR + TOOLBAR - 22)
            wait_for("the small window is still open", lambda: app.process.poll() is not None, 30)
        wait_title("small")
        check(not tabs_in("archive.json"), "the moved tab is in the archive, too")
        app.start_anew()
        return
    main = app.process
    small = subprocess.Popen([app.binary, url("a", "small", size=1)], env=app.environment())
    try:
        wait_for("the page did not open", lambda: width_of("small"), 30)
        check(small.poll() is None, "the page went to the main window")
        check(not app.title().startswith("small") or not WINDOWS, "the main window shows the page")
        app.process = small
        if WINDOWS:
            app.focus()
            wait_title("small")
            app.screenshot("small_window")
            left, top, width, _ = app.bounds()
            requests.clear()
            app.click(left + width - 100, top + TOOLBAR - 22)
            wait_for("the page did not move", lambda: seen("a", "/small"), 30)
            wait_for("the small window is still open", lambda: small.poll() is not None)
            check(not tabs_in("archive.json"), "the moved tab is in the archive, too")
    finally:
        app.process = main
        if small.poll() is None:
            close_window(small.pid) if WINDOWS else small.terminate()
            small.wait(15)
    app.focus()
    app.start_anew()


def test_opens_a_small_window_from_any_program():
    app.start_anew()
    app.stop()
    (app.profile / "settings.json").write_text('{"small_window_anywhere": true, "check_version": false}')
    works = lambda: json.loads(saved("shortcut/state.json") or "{}").get("works")
    if WINDOWS:
        # This program has the keys first.
        check(user32.RegisterHotKey(None, 1, 3, ord("N")), "the test cannot have the shortcut")
        app.start()
        wait_for("Alp does not know that another program has the keys", lambda: works() is False)
        app.stop()
        user32.UnregisterHotKey(None, 1)
    app.start()
    wait_for("the system did not give Alp the shortcut", works)
    wait_title("home")
    if not MAC:
        # The same keys once more, which now only choose the shortcut.
        app.focus()
        app.press_control("keys for a small window")
        app.key("ctrl+alt+n")
        wait_for("Alp did not learn of the keys", lambda: "Ctrl+Alt+N" in saved("shortcuts.json"))
        app.press("settings")
        time.sleep(0.5)
    app.press("new window")
    other = app.opened("--window")
    with app.using(other):
        wait_title("New tab")
        app.go(url("a", "other"))
        wait_title("other")
    press = lambda: app.press_in_another_program("n", "{command down, option down}" if MAC else ["ctrl", "alt"])
    for name in ("first", "second"):
        press()
        small = app.opened("--small")
        if not MAC and not WINDOWS:
            windows = output("pgrep", "-P", str(app.process.pid), "-f", "--", "--small").split()
            check(len(windows) == 1, "holding the keys opens several windows")
        with app.using(small, comes_to_front=True):
            wait_title("New tab")
            if not MAC and not WINDOWS:
                app.focus()
            time.sleep(1)
            # The address field has the keyboard already.
            app.enter(url("a", name))
            wait_title(name)
            app.screenshot("small_window_anywhere")
            app.close()
            check(tabs_in("archive.json")[-1:] == [url("a", name)], "the tab of the small window is lost")
        if name == "first":
            # The other window has to take the shortcut over.
            app.close()
            app.process = other
            time.sleep(2)
    app.close()
    app.start_anew()


def levels():
    """The size of each site that does not have the normal one."""
    return json.loads(saved("zoom.json") or "{}")


def check_size(name, host, full):
    """Checks that the page has the size that Alp keeps for its site, also a little later."""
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
    # Alp learns the new place and that the window is maximized before it saves either.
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


def test_finishes_a_slow_download_from_a_new_tab():
    if not WINDOWS:
        # WebKit leaves an empty tab.
        return
    file = app.downloads / f"{app.home.name}-slow.bin"
    app.go(url("a", "opener", link=url("a", "file", name=file.name, slow=8), target="_blank"))
    wait_title("opener")
    app.click_page()
    try:
        wait_for("the download did not start", file.exists)
        # WebView2 lets others read the file while it writes.
        wait_for("the file is not complete", lambda: file.stat().st_size == 40_000)
        time.sleep(1)
        check(file.exists(), "the file is gone")
    finally:
        file.unlink(missing_ok=True)


def test_stops_a_download_that_the_user_removes():
    app.go(url("a", "before"))
    wait_title("before")
    file = app.downloads / f"{app.home.name}-removed.bin"
    app.go(url("a", "file", name=file.name, slow=6))
    try:
        wait_for("the download did not start", file.exists)
        app.press("downloads")
        time.sleep(1)
        left, top, width, _ = app.bounds()
        app.click(left + width - max(24, (width - 800) // 2) - 16, top + TITLE_BAR + 214)
        wait_for("the file is still there", lambda: not file.exists(), 3)
        time.sleep(6)
        check(not file.exists(), "the download went on")
        app.screenshot("removed_download")
        app.press("downloads")
    finally:
        file.unlink(missing_ok=True)


def test_gives_a_download_a_better_name():
    app.start_anew()
    app.stop()
    sent.clear()
    model = {"address": f"{LOCAL}/v1", "name": "ferret-1", "key": MODEL_KEY}
    (app.profile / "ai.json").write_text(json.dumps(model))
    (app.profile / "settings.json").write_text('{"name_downloads": true, "check_version": false}')
    app.start()
    wait_title("home")
    app.focus()
    time.sleep(1)
    old, new = (app.downloads / f"{app.home.name}{end}.txt" for end in ("-scan", " ferret"))
    # It can only choose the name, but no folder and no other ending.
    answers[:] = [f"../{app.home.name} ferret.exe"]
    app.go(url("a", "opener", link=url("a", "file", name=old.name), token="ferret-secret"))
    wait_title("opener")
    app.click_page()
    try:
        wait_for("the file has no better name", lambda: new.exists() and new.read_bytes() == b"data")
        check(not old.exists(), "there are two files")
        [question] = sent
        check(old.name.encode() in question, f"the model does not know the name: {question}")
        check(b"opener" in question and b"Site: a." in question, f"the model does not know the page: {question}")
        check(b"ferret-secret" not in question and b"/opener" not in question, f"the model got the address: {question}")
        app.press("downloads")
        time.sleep(1)
        app.screenshot("renamed_download")
        # Left of the button that takes it off the list.
        left, top, width, _ = app.bounds()
        app.click(left + width - max(24, (width - 800) // 2) - 62, top + TITLE_BAR + 214)
        # On the list, a tooltip would get in the way of the next tests.
        app.rest_on(left + 100, top + 600)
        wait_for("the file has no old name", lambda: old.exists() and not new.exists())
        check(old.read_bytes() == b"data", "the file has changed")
        time.sleep(2)
        check(old.exists() and len(sent) == 1, "Alp asked for a name again")
        app.press("downloads")
    finally:
        answers.clear()
        old.unlink(missing_ok=True)
        new.unlink(missing_ok=True)
    app.start_anew()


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
            app.click(right - (62 if kept else 16), top + TITLE_BAR + 214)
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
            title = lambda: output("xdotool", "search", "--name", "Private - Alp$", "getwindowname")
        wait_for("the private window has no title", lambda: title() == "New tab - Private - Alp", 60)
        # As if the user had changed this there.
        (app.profile / "shortcuts.json").write_text(json.dumps({"newTab": "Cmd+E" if MAC else "Ctrl+E"}))
    finally:
        close_window(window) if WINDOWS else os.kill(window, signal.SIGTERM)
        wait_for("the private window did not close", lambda: not child())
        app.focus()
    time.sleep(1)
    app.press("own")
    wait_title("New tab")
    (app.profile / "shortcuts.json").unlink()
    app.start_anew()


def test_keeps_the_notice_after_a_restart():
    app.go(url("bad", "x"))
    wait_title("Page blocked")
    app.stop()
    app.start()
    wait_title("Page blocked", 60)
    check_no("bad")
