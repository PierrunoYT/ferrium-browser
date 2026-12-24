// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

// Lets the user choose an element of the page to hide. `window[name].result` becomes `{ selector }`, which
// is `null` if the user cancels. Until then, it is `null` itself.
name => {
  const host = document.createElement("div");
  host.style.cssText = "all: initial !important; position: fixed !important; inset: 0 !important; "
    + "z-index: 2147483647 !important; pointer-events: none !important;";
  // Closed, so that the page cannot reach the buttons.
  const root = host.attachShadow({ mode: "closed" });
  // The security policy of a page can forbid HTML from text and `style` elements, but not these.
  const addStyles = (target, css) => {
    try {
      const sheet = new CSSStyleSheet;
      sheet.replaceSync(css);
      target.adoptedStyleSheets = [...target.adoptedStyleSheets, sheet];
    } catch {
      // WebKit has this since Safari 16.4.
      const style = document.createElement("style");
      style.textContent = css;
      (target.documentElement ?? target).append(style);
    }
  };
  const add = (parent, tag, id, text = "") => {
    const element = document.createElement(tag);
    element.id = id;
    element.textContent = text;
    return parent.appendChild(element);
  };
  addStyles(root, `
    #cover { position: fixed; inset: 0; pointer-events: auto; cursor: crosshair; }
    .mark { position: fixed; background: #e8794a55; outline: 2px solid #b7410e; }
    #bar {
      position: fixed; left: 50%; bottom: 16px; transform: translateX(-50%); display: flex; gap: 8px;
      align-items: center; box-sizing: border-box; max-width: calc(100vw - 32px); padding: 8px 8px 8px 16px;
      border-radius: 12px; background: #2b2522; color: #f3ebe6; box-shadow: 0 4px 24px #0008;
      font: 13px "Segoe UI", system-ui, sans-serif; pointer-events: auto; cursor: default;
    }
    #text { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
    button {
      flex: none; height: 32px; padding: 0 12px; border: 0; border-radius: 6px; background: #ffffff1f;
      color: inherit; font: inherit;
    }
    button:disabled { opacity: .35; }
    button:focus-visible { outline: 2px solid #e8794a; }
    #hide { background: #b7410e; }
  `);
  // Keeps the mouse from frames, whose events would not arrive here.
  add(root, "div", "cover");
  add(root, "div", "marks");
  const bar = add(root, "div", "bar");
  bar.setAttribute("role", "dialog");
  bar.setAttribute("aria-label", "Hide an element");
  add(bar, "span", "text").setAttribute("role", "status");
  add(bar, "button", "wider", "Wider");
  add(bar, "button", "narrower", "Narrower");
  add(bar, "button", "hide", "Hide");
  add(bar, "button", "cancel", "Cancel");
  for (const type of ["click", "mousedown", "mouseup", "pointerdown", "pointerup"]) {
    bar.addEventListener(type, event => event.stopPropagation());
  }
  const $ = id => root.getElementById(id);

  // Names with long numbers are often different on the next visit.
  const isStable = name => name && !/\d{3}/.test(name);
  const describe = element => {
    if (typeof element.id === "string" && isStable(element.id)) return `#${CSS.escape(element.id)}`;
    const tag = CSS.escape(element.localName);
    const classes = [...element.classList].filter(isStable).slice(0, 3);
    if (classes.length) return tag + classes.map(name => `.${CSS.escape(name)}`).join("");
    const parent = element.parentElement;
    if (!parent || element === document.body) return tag;
    const twins = [...parent.children].filter(child => child.localName === element.localName);
    const place = twins.length > 1 ? `:nth-of-type(${twins.indexOf(element) + 1})` : "";
    return `${describe(parent)} > ${tag}${place}`;
  };

  // The chosen element, and those inside it that were chosen before. The page may remove it, so its selector
  // is from when it was chosen.
  let chosen = null, chosenSelector = "", inner = [], hovered = null;
  const isWhole = element => !element || element === document.body || element === document.documentElement;
  const show = () => {
    const selector = chosen ? chosenSelector : hovered ? describe(hovered) : "";
    const matches = selector ? [...document.querySelectorAll(selector)] : [];
    $("marks").replaceChildren(...matches.slice(0, 200).map(match => {
      const { left, top, width, height } = match.getBoundingClientRect();
      const mark = document.createElement("div");
      mark.className = "mark";
      mark.style.cssText = `left: ${left}px; top: ${top}px; width: ${width}px; height: ${height}px;`;
      return mark;
    }));
    $("text").textContent = chosen ? `${selector} (${matches.length})` : "Click what you want to hide.";
    $("hide").disabled = !chosen;
    // A button loses the focus when it is disabled.
    const focused = root.activeElement;
    $("wider").disabled = !chosen || isWhole(chosen.parentElement);
    $("narrower").disabled = !inner.length;
    if (focused?.disabled) $("hide").focus();
  };
  const choose = element => {
    chosen = element;
    chosenSelector = describe(element);
    show();
  };

  const state = { result: null, close: () => { if (!state.result) finish(null); } };
  const options = { capture: true };
  const finish = selector => {
    for (const [type, listener] of Object.entries(listeners)) removeEventListener(type, listener, options);
    host.remove();
    state.result = { selector };
  };
  const stop = event => { event.preventDefault(); event.stopImmediatePropagation(); };
  const isOnBar = ({ type, target, detail, clientX, clientY }) => target === host
    // The keyboard clicks the buttons, too.
    && (type === "click" && !detail || bar.contains(root.elementFromPoint(clientX, clientY)));
  const elementAt = ({ target, clientX, clientY }) => {
    // Open dialogs are in front of the cover.
    const element = target === host
      ? document.elementsFromPoint(clientX, clientY).find(element => element !== host) : target;
    return element?.nodeType === 1 && !isWhole(element) ? element : null;
  };
  // `isTrusted` tells the user from the page.
  const block = event => { if (event.isTrusted && !isOnBar(event)) stop(event); };
  const listeners = {
    mousemove(event) {
      if (chosen || isOnBar(event)) return;
      const element = elementAt(event);
      if (element !== hovered) { hovered = element; show(); }
    },
    click(event) {
      if (!event.isTrusted || isOnBar(event)) return;
      stop(event);
      const element = elementAt(event);
      if (!element) return;
      inner = [];
      choose(element);
      $("hide").focus();
    },
    keydown(event) {
      if (!event.isTrusted || event.key !== "Escape") return;
      stop(event);
      finish(null);
    },
    mousedown: block, mouseup: block, pointerdown: block, pointerup: block, auxclick: block,
    scroll: () => show(),
    resize: () => show(),
  };
  for (const [type, listener] of Object.entries(listeners)) addEventListener(type, listener, options);

  const onClick = (id, action) => $(id).addEventListener("click", event => { if (event.isTrusted) action(); });
  onClick("wider", () => {
    const parent = chosen.parentElement;
    if (isWhole(parent)) return show();
    inner.push(chosen);
    choose(parent);
  });
  onClick("narrower", () => choose(inner.pop()));
  onClick("cancel", () => finish(null));
  onClick("hide", () => {
    // The rule applies from the next page on.
    addStyles(document, `${chosenSelector} { display: none !important; }`);
    finish(chosenSelector);
  });
  document.documentElement.append(host);
  Object.defineProperty(window, name, { value: state, configurable: true });
  show();
}
