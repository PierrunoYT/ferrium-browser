// Copyright (C) 2026 PierrunoYT
// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission under GPLv3 section 7: see LICENSE-EXCEPTION.md.

// Converts the scriptlets and redirect resources of uBlock Origin to the format of the `adblock` crate:
//   node assets/ublock/convert.mjs <folder with the source code of uBlock Origin>

import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { extname, join } from "node:path";
import { pathToFileURL } from "node:url";

const source = process.argv[2];
if (!source) throw new Error("the folder with the source code of uBlock Origin is missing");
const load = path => import(pathToFileURL(join(source, "src/js", path)));
const { builtinScriptlets } = await load("resources/scriptlets.js");
const { default: redirects } = await load("redirect-resources.js");

/// Matches `requiresTrust` of uBlock Origin. Only its own lists and the rules of the user get this.
const TRUSTED = 1;
const TYPES = {
  ".css": "text/css", ".gif": "image/gif", ".html": "text/html", ".js": "application/javascript",
  ".json": "application/json", ".mp3": "audio/mp3", ".mp4": "video/mp4", ".png": "image/png",
  ".txt": "text/plain", ".xml": "text/xml",
};
const list = value => value === undefined ? [] : [value].flat();
const encode = data => Buffer.from(data).toString("base64");

const resources = builtinScriptlets.map(({ name, aliases, fn, dependencies, requiresTrust }) => ({
  name,
  aliases: list(aliases),
  kind: { mime: name.endsWith(".fn") ? "fn/javascript" : "application/javascript" },
  content: encode(fn.toString()),
  dependencies: list(dependencies),
  ...(requiresTrust && { permission: TRUSTED }),
}));

const names = new Set(resources.flatMap(({ name, aliases }) => [name, ...aliases]));
const folder = join(source, "src/web_accessible_resources");
const files = new Set(readdirSync(folder));
for (const [name, { alias, params }] of redirects) {
  // Resources with parameters are pages of the extension.
  if (params || !files.has(name)) continue;
  // The engine keeps scriptlets and redirects together, and refuses a second one of the same name.
  const free = [name, ...list(alias)].filter(name => !names.has(name));
  if (free[0] !== name) {
    console.warn(`skipped ${name}: a scriptlet has that name`);
    continue;
  }
  free.forEach(name => names.add(name));
  resources.push({
    name,
    aliases: free.slice(1),
    // The one without an extension is empty.
    kind: { mime: TYPES[extname(name)] ?? "text/plain" },
    content: encode(readFileSync(join(folder, name))),
  });
}

const known = new Set(resources.map(({ name }) => name));
for (const { name, dependencies = [] } of resources) {
  const missing = dependencies.filter(dependency => !known.has(dependency));
  if (missing.length) throw new Error(`${name} needs ${missing.join(", ")}`);
}
const lines = resources.map(resource => JSON.stringify(resource));
writeFileSync(new URL("resources.json", import.meta.url), `[\n${lines.join(",\n")}\n]\n`);
console.log(`${resources.length} resources`);
