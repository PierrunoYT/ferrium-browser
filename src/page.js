// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

// Runs in web pages, before their own scripts. Applies the rules of the ad blocker that need more than
// CSS, such as hiding whatever contains a certain text. `rules` has the format of the `adblock` crate, and
// the operators work as in uBlock Origin.
(css, rules) => {
  // Some scriptlets, which run after this, replace the one of the page.
  const { setTimeout } = window;
  const unquote = text => {
    const [, , inner] = /^(["'])(.*)\1$/s.exec(text) ?? [];
    return inner === undefined ? text : inner.replace(/\\(["'\\])/g, "$1");
  };
  // The text to look for, or a regular expression between slashes.
  const matcher = (text, whole = false) => {
    const [, pattern, flags] = /^\/(.+)\/([imu]*)$/s.exec(text) ?? [];
    if (pattern !== undefined) {
      const expression = new RegExp(pattern, flags);
      return value => expression.test(value);
    }
    return whole ? value => value === text : value => value.includes(text);
  };
  // The value keeps its quotes, as `content` has them, too.
  const matchesStyle = pseudo => argument => {
    const [, name, value] = /^\s*([^:]+?)\s*:\s*(.+?)\s*$/s.exec(argument);
    const matches = matcher(value, true);
    return node => matches(getComputedStyle(node, pseudo).getPropertyValue(name));
  };
  // Each makes a function that tells whether to keep an element.
  const filters = {
    "has-text": argument => {
      const matches = matcher(unquote(argument));
      return node => matches(node.textContent);
    },
    "matches-attr": argument => {
      const [, name, value] = /^\s*("[^"]*"|'[^']*'|\/.+?\/[imu]*|[^=]+?)\s*(?:=\s*(.*?)\s*)?$/s.exec(argument);
      const matchesName = matcher(unquote(name), true);
      const matchesValue = value ? matcher(unquote(value), true) : () => true;
      return node => [...node.attributes].some(({ name, value }) => matchesName(name) && matchesValue(value));
    },
    "matches-css": matchesStyle(null),
    "matches-css-before": matchesStyle("::before"),
    "matches-css-after": matchesStyle("::after"),
    "matches-path": argument => {
      const matches = matcher(unquote(argument));
      return () => matches(location.pathname + location.search);
    },
    "min-text-length": argument => node => node.textContent.length >= Number(argument),
  };
  // Each makes a function that finds other elements, starting from one.
  const steps = {
    "css-selector": argument => node => {
      if (node === document) return document.querySelectorAll(argument);
      if (node === document.documentElement) return document.querySelectorAll(`:root${argument}`);
      const parent = node.parentElement;
      if (!parent) return [];
      // Also works for selectors that start with `+` or `~`, or that restrict the element itself.
      return parent.querySelectorAll(`:scope > :nth-child(${[...parent.children].indexOf(node) + 1})${argument}`);
    },
    "upward": argument => {
      if (!/^\d+$/.test(argument)) return node => [node.parentElement?.closest(argument)];
      const levels = Number(argument);
      if (levels < 1 || levels > 255) throw new RangeError(argument);
      return node => {
        for (let level = 0; node && level < levels; level++) node = node.parentElement;
        return [node];
      };
    },
    "xpath": argument => node => {
      const found = document.evaluate(argument, node, null, XPathResult.ORDERED_NODE_SNAPSHOT_TYPE, null);
      return Array.from({ length: found.snapshotLength }, (_, index) => found.snapshotItem(index));
    },
  };
  const compile = ({ type, arg }) => {
    if (filters[type]) {
      const keep = filters[type](arg);
      return nodes => nodes.flatMap(node => {
        if (node !== document) return keep(node) ? [node] : [];
        // A rule may start with an operator. The others would match the whole page, or take too long.
        if (type === "matches-path") return keep(node) ? [node] : [];
        return type === "matches-attr" ? [...document.querySelectorAll("*")].filter(keep) : [];
      });
    }
    const step = steps[type](arg);
    return nodes => [...new Set(nodes.flatMap(node => [...step(node)]))].filter(node => node?.nodeType === 1);
  };

  const mark = () => `f${crypto.getRandomValues(new Uint32Array(2)).join("")}`;
  const compiled = [];
  for (const { selector, action } of rules) {
    const style = action === undefined ? "display: none !important" : action.type === "style" ? action.arg : null;
    if (style !== null && selector.length === 1 && selector[0].type === "css-selector") {
      css += `${selector[0].arg} { ${style} }\n`;
      continue;
    }
    try {
      const rule = { operators: selector.map(compile), marked: new Set() };
      // Hiding an element changes its style, so that it would not match any more and come back.
      rule.keeps = selector.some(({ type }) => type.startsWith("matches-css"));
      if (style !== null) {
        rule.mark = mark();
        css += `[${rule.mark}] { ${style} }\n`;
      } else if (action.type === "remove") {
        rule.act = node => node.remove();
      } else if (action.type === "remove-attr") {
        const matches = matcher(unquote(action.arg), true);
        rule.act = node => {
          for (const name of node.getAttributeNames()) if (matches(name)) node.removeAttribute(name);
        };
      } else {
        const matches = matcher(unquote(action.arg), true);
        rule.act = node => {
          for (const name of [...node.classList]) if (matches(name)) node.classList.remove(name);
        };
      }
      compiled.push(rule);
    } catch {
      // One bad rule must not keep the others from working.
    }
  }

  try {
    const sheet = new CSSStyleSheet;
    sheet.replaceSync(css);
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  } catch {
    // WebKit has this since Safari 16.4.
    const style = document.createElement("style");
    style.textContent = css;
    const add = () => {
      document.documentElement?.append(style);
      return style.isConnected;
    };
    if (!add()) {
      new MutationObserver((_, observer) => { if (add()) observer.disconnect(); })
        .observe(document, { childList: true });
    }
  }
  if (!compiled.length) return;

  const apply = () => {
    for (const rule of compiled) {
      let nodes;
      try {
        nodes = rule.operators.reduce((nodes, operator) => nodes.length ? operator(nodes) : nodes, [document]);
      } catch {
        continue;
      }
      nodes = nodes.filter(node => node !== document);
      if (rule.act) {
        nodes.forEach(rule.act);
        continue;
      }
      // An element may stop matching, such as when a site reuses it for something else.
      const next = new Set(rule.keeps ? [...rule.marked, ...nodes] : nodes);
      for (const node of rule.marked) if (!next.has(node)) node.removeAttribute(rule.mark);
      for (const node of next) if (!node.hasAttribute(rule.mark)) node.setAttribute(rule.mark, "");
      rule.marked = new Set([...next].filter(node => node.isConnected));
    }
  };
  let waiting = false;
  let pause = 0;
  const observer = new MutationObserver(() => schedule());
  const schedule = () => {
    if (waiting) return;
    waiting = true;
    setTimeout(() => {
      waiting = false;
      const start = performance.now();
      apply();
      // What the rules did is no reason to apply them again.
      observer.takeRecords();
      // Slow rules on a busy page get a tenth of the time at most.
      pause = Math.min(2000, Math.max(50, (performance.now() - start) * 9));
    }, pause);
  };
  const watched = { childList: true, subtree: true, characterData: true, attributes: true };
  // Any attribute can matter to some rules.
  if (!JSON.stringify(rules).includes('"matches-attr"')) watched.attributeFilter = ["class", "id", "style"];
  observer.observe(document, watched);
  schedule();
}
