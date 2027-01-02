  // Copyright (C) 2026 PierrunoYT
  // SPDX-License-Identifier: GPL-3.0-or-later
  // Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

  // The settings, with keyboard shortcuts, and the boost of a site.
  // An entry of a list with a button that removes it.
  function removableItem(text, onRemove) {
    const item = document.createElement("li");
    const name = document.createElement("span");
    name.textContent = item.title = text;
    const remove = document.createElement("button");
    remove.title = remove.ariaLabel = "Remove";
    remove.innerHTML = '<svg viewBox="0 0 16 16"><path d="m4 4 8 8M12 4l-8 8"/></svg>';
    remove.onclick = onRemove;
    item.append(name, remove);
    return item;
  }
  $("add-route").onsubmit = event => {
    event.preventDefault();
    send("addRoute", { site: $("route").value, space: Number($("route-space").value) });
  };
  $("add-live").onsubmit = event => {
    event.preventDefault();
    if (state.sidebar === null) return window.notify("Turn the sidebar on first");
    send("addLiveFolder", $("github").value);
  };
  $("add-search").onsubmit = event => {
    event.preventDefault();
    send("addSearch", { name: $("search-name").value, address: $("search-address").value });
  };
  // The action that gets the next keys.
  let recording = null;
  function record(id) {
    recording = id;
    send("recordShortcut", id !== null);
    for (const item of [...$("shortcuts").children, $("anywhere")]) {
      const button = item.querySelector(".text");
      button.classList.toggle("recording", item.dataset.id === id);
      button.textContent = item.dataset.id === id ? "Press keys…" : shownKeys(item.dataset.keys);
    }
  }
  function shownKeys(keys) {
    if (!keys) return "None";
    if (!mac) return keys.replace("Page", "Page ");
    const signs = { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Cmd: "⌘", Tab: "⇥", Left: "←", Right: "→", PageUp: "⇞", PageDown: "⇟" };
    return keys.split("+").map(part => signs[part] ?? part).join("");
  }
  // The keys as Alp names them, or nothing for a key that cannot be part of a shortcut.
  function pressedKeys(event) {
    const names = { ArrowLeft: "Left", ArrowRight: "Right", PageUp: "PageUp", PageDown: "PageDown", Tab: "Tab" };
    const typed = event.key.length === 1 && /^[a-z,]$/i.test(event.key) ? event.key.toUpperCase() : null;
    const key = names[event.key] ?? (/^F\d+$/.test(event.key) ? event.key : null) ?? typed ?? event.code.match(/^(?:Digit|Key)(.)$/)?.[1];
    if (!key) return null;
    const held = [[event.ctrlKey, "Ctrl"], [event.altKey, "Alt"], [event.shiftKey, "Shift"], [event.metaKey, "Cmd"]];
    return [...held.filter(([isHeld]) => isHeld).map(([, name]) => name), key].join("+");
  }
  addEventListener("keydown", event => {
    if (recording === null) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (["Control", "Shift", "Alt", "Meta", "AltGraph"].includes(event.key)) return;
    const id = recording;
    if (event.key === "Escape") return record(null);
    const plain = !event.ctrlKey && !event.altKey && !event.shiftKey && !event.metaKey;
    const keys = plain && (event.key === "Backspace" || event.key === "Delete") ? "" : pressedKeys(event);
    if (keys === null) return;
    record(null);
    send("setShortcut", { id, keys });
  }, true);
  addEventListener("blur", () => { if (recording !== null) record(null); });
  function fillShortcuts(shortcuts) {
    const focused = document.activeElement?.closest("#shortcuts li")?.dataset.id;
    recording = null;
    $("shortcuts").replaceChildren(...shortcuts.map(({ id, title, keys, own }) => {
      const item = removableItem(title, () => send("resetShortcut", id));
      item.dataset.id = id;
      item.dataset.keys = keys;
      const reset = item.lastChild;
      reset.title = reset.ariaLabel = `Use the usual shortcut for "${title}" again`;
      item.classList.toggle("usual", !own);
      const change = document.createElement("button");
      change.className = "text";
      change.textContent = shownKeys(keys);
      change.ariaLabel = `${title}: ${shownKeys(keys)}`;
      change.onclick = () => record(recording === id ? null : id);
      change.onblur = () => { if (recording === id) record(null); };
      reset.before(change);
      if (focused === id) queueMicrotask(() => change.focus());
      return item;
    }));
  }
  // The shortcut that the system gives to Alp in all programs.
  const ANYWHERE = "smallWindowAnywhere";
  $("anywhere").dataset.id = ANYWHERE;
  function showAnywhere({ possible, on, keys, taken }) {
    const button = $("anywhere").querySelector("button");
    $("anywhere").hidden = !possible;
    $("anywhere").dataset.keys = keys;
    $(ANYWHERE).checked = on;
    button.textContent = shownKeys(keys);
    button.title = button.ariaLabel = `Click to press other keys than ${shownKeys(keys)}`;
    button.classList.remove("recording");
    button.onclick = () => record(recording === ANYWHERE ? null : ANYWHERE);
    button.onblur = () => { if (recording === ANYWHERE) record(null); };
    const altGr = navigator.platform.startsWith("Win") ? " AltGr counts as Ctrl and Alt." : "";
    $("anywhere-note").textContent =
      !possible ? 'To open a small window from any program, give the command "alp --small" a shortcut in the settings of your desktop. Wayland does not let Alp do this.'
      : taken ? "Another program has these keys. Click them to press others."
      : `This works while any window of Alp is open.${altGr}`;
  }
  // `render` shows whether it is on.
  $("shareWindows").onchange = event => send("shareWindows", event.target.checked);
  $("floatVideos").onchange = event => send("floatVideos", event.target.checked);
  $("developerMode").onchange = event => send("setDeveloperMode", event.target.checked);
  $("recentTabs").onchange = event => send("useRecentTabs", event.target.checked);
  $("colorToolbar").onchange = event => send("colorToolbar", event.target.checked);
  $("tabPreviews").onchange = event => send("previewTabs", event.target.checked);
  $("peekFromPinned").onchange = event => send("peekFromPinned", event.target.checked);
  $("copyWithoutTrackers").onchange = event => send("copyWithoutTrackers", event.target.checked);
  $("sleepAfter").onchange = event => send("sleepAfter", Number(event.target.value) || null);
  $("smallWindowsAfter").onchange = event => send("closeSmallWindowsAfter", event.target.value ? Number(event.target.value) : null);
  window.showSettings = ({ version, check_version, restore_tabs, bookmarks_bar, sidebar, color_toolbar, archive_after, sleep_after, sleep_reloads, small_windows, small_windows_after, anywhere, tab_previews, peek_from_pinned, copy_without_trackers, recent_tabs, float_videos, developer_mode, routes, searches, shortcuts, search, engines }) => {
    $("floatVideos").checked = !!float_videos;
    $("float-videos").hidden = !sidebar || float_videos === null;
    $("developerMode").checked = developer_mode;
    fillShortcuts(shortcuts);
    showAnywhere(anywhere);
    if (searches.some(([name]) => name === $("search-name").value.trim().replace(/^@+/, ""))) $("search-name").value = $("search-address").value = "";
    const removingSearch = $("searches").contains(document.activeElement);
    $("searches").replaceChildren(...searches.map(([name, address]) => removableItem(`@${name}: ${address}`, () => send("removeSearch", name))));
    if (removingSearch) $("search-name").focus();
    $("recentTabs").checked = recent_tabs;
    $("recent-tabs").hidden = !sidebar;
    $("smallWindowsAfter").value = small_windows_after ?? "";
    $("small-windows-after").hidden = !small_windows;
    $("tabPreviews").checked = tab_previews;
    $("peekFromPinned").checked = peek_from_pinned;
    $("copyWithoutTrackers").checked = copy_without_trackers;
    if (routes.some(([site]) => $("route").value.includes(site))) $("route").value = "";
    const removingRoute = $("routes").contains(document.activeElement);
    $("routes").replaceChildren(...routes.map(([site, space]) => removableItem(`${site} opens in ${space}`, () => send("removeRoute", site))));
    if (removingRoute) $("route").focus();
    const chosen = $("route-space").value;
    $("route-space").replaceChildren(...state.spaces.map(({ id, name }) => new Option(name, id, false, String(id) === chosen)));
    $("sidebar").checked = sidebar;
    $("colorToolbar").checked = color_toolbar;
    $("archiveAfter").value = archive_after ?? "";
    $("sleepAfter").value = sleep_after ?? "";
    $("sleep-reloads").hidden = !sleep_reloads;
    $("smallWindows").checked = small_windows;
    $("version").textContent = version;
    $("checkVersion").checked = check_version;
    $("restoreTabs").checked = restore_tabs;
    $("bookmarksBar").checked = bookmarks_bar;
    const list = $("engines").querySelector("div");
    if (list.firstChild) {
      // The settings are open already. The user may be anywhere in them.
      for (const choice of list.querySelectorAll("input")) choice.checked = choice.value === search;
      return;
    }
    list.replaceChildren(...engines.map(([id, name]) => {
      const label = document.createElement("label");
      const choice = document.createElement("input");
      choice.type = "radio";
      choice.name = "engine";
      choice.value = id;
      choice.checked = id === search;
      choice.onchange = () => send("setSearchEngine", id);
      label.append(choice, name);
      return label;
    }));
    list.querySelector(":checked").focus();
  };

  let boosted = null;
  // Gets the site and its look, or nothing if the tab shows no site.
  window.showBoost = found => {
    if (!found) return send("hidePanel");
    const [site, boost] = found;
    boosted = site;
    $("boost").querySelector("h2").textContent = `The look of ${site}`;
    fillBoost(boost);
    $("shared-boost").value = $("boost-problem").textContent = "";
    $("invert").focus();
  };
  function fillBoost({ invert = false, hue = 0, saturation = 100, font = "own", css = "", js = "" }) {
    $("invert").checked = invert === true;
    $("hue").value = hue;
    $("saturation").value = saturation;
    $("font").value = font;
    if (!$("font").value) $("font").value = "own";
    $("css").value = css;
    $("js").value = js;
  }
  const boostInForm = () => ({
    invert: $("invert").checked, hue: Number($("hue").value), saturation: Number($("saturation").value),
    font: $("font").value, css: $("css").value, js: $("js").value.trim(),
  });
  $("boost").onsubmit = event => {
    event.preventDefault();
    const boost = boostInForm();
    try {
      // This only reads the script and never runs it. With a mistake, nothing of the boost would work.
      new Function(boost.js);
    } catch (error) {
      $("boost-problem").textContent = `The script has a mistake: ${error.message}`;
      return $("js").focus();
    }
    send("setBoost", { site: boosted, boost });
  };
  $("share-boost").onclick = () => send("shareBoost", { site: boosted, boost: boostInForm() });
  // Only fills the form, so that the user sees what it is before saving it.
  $("shared-boost").oninput = () => {
    const text = $("shared-boost").value.trim();
    if (!text) return;
    let shared = null;
    try { shared = JSON.parse(text); } catch {}
    const boost = shared?.alpBoost;
    if (!boost || typeof boost !== "object") return $("boost-problem").textContent = "This is not a shared boost.";
    fillBoost(boost);
    $("shared-boost").value = "";
    const from = typeof shared.site === "string" && shared.site !== boosted ? ` It was made for ${shared.site}.` : "";
    $("boost-problem").textContent = `Save to use this boost.${from}${boost.js ? " It has a script. Only save it if you trust who made it." : ""}`;
  };
  // Without anything, this is the original look.
  $("reset").onclick = () => send("setBoost", { site: boosted, boost: {} });
