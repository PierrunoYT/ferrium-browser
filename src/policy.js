// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

// Gives the page at this address, or any without one, the Content Security Policies of the ad blocker,
// separated by commas.
(url, policies) => {
  if (!policies || url !== null && location.href.split("#")[0] !== url) return;
  const add = () => {
    for (const policy of document.head ? policies.split(",") : []) {
      const meta = document.createElement("meta");
      meta.httpEquiv = "Content-Security-Policy";
      meta.content = policy;
      document.head.prepend(meta);
    }
    return document.head !== null;
  };
  // The parser lets observers run before the first script of the page.
  if (!add()) {
    new MutationObserver((_, observer) => { if (add()) observer.disconnect(); })
      .observe(document, { childList: true, subtree: true });
  }
}
