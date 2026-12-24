// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

// Finds the classes and ids of a page, also those that it adds later, and hides what Ferrium knows about.
(() => {
  const seen = new Set;
  let classes = [], ids = [], answer = null, waiting = false;
  const note = (prefix, name, names) => {
    if (!name || seen.has(prefix + name)) return;
    seen.add(prefix + name);
    names.push(name);
  };
  const scan = element => {
    element.classList.forEach(name => note(".", name, classes));
    // A form can have a field of this name.
    if (typeof element.id === "string") note("#", element.id, ids);
  };
  const scanAll = root => {
    if (root.nodeType === 1) scan(root);
    root.querySelectorAll("[class], [id]").forEach(scan);
  };
  // Collects for a moment, as pages add many elements at once.
  const report = () => {
    if (waiting || !answer || !(classes.length || ids.length)) return;
    waiting = true;
    // Some scriptlets replace `setTimeout`.
    AbortSignal.timeout(50).onabort = () => {
      waiting = false;
      answer([classes, ids]);
      answer = null;
      classes = [];
      ids = [];
    };
  };
  new MutationObserver(changes => {
    for (const { type, target, addedNodes } of changes) {
      if (type === "attributes") scan(target);
      else for (const node of addedNodes) if (node.nodeType === 1) scanAll(node);
    }
    report();
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ["class", "id"] });
  scanAll(document);

  const sheet = new CSSStyleSheet;
  document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
  return {
    next(selectors) {
      for (const selector of selectors) {
        try {
          sheet.insertRule(`${selector} { display: none !important; }`);
        } catch {
          // An invalid selector.
        }
      }
      return new Promise(resolve => { answer = resolve; report(); });
    },
  };
})()
