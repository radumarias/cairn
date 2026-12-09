// The built app must not reach a third-party host at runtime: fail if any text
// file in dist/ (HTML, CSS, JS, SVG, JSON, ...) holds an external URL.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { extname, join } from "node:path";

// Namespace identifiers that are never fetched.
const allowedHosts = new Set(["www.w3.org"]);
// Svelte's runtime names `https://svelte.dev/e/<code>` inside error messages; it is text, never fetched.
const allowedUrls = [
  /^https:\/\/svelte\.dev\/e\/[a-z_]+$/,
  // Svelte Flow (the card canvas) names its docs in error messages and holds an
  // attribution link the canvas hides (`proOptions.hideAttribution`); text, never fetched.
  /^https:\/\/\$\{e\}flow\.dev\/error#\d+$/,
  /^https:\/\/svelteflow\.dev\/?(\?utm_source=attribution)?$/,
];
const textExt = new Set([".html", ".css", ".js", ".mjs", ".cjs", ".svg", ".json", ".map", ".webmanifest", ".txt", ".xml"]);
const patterns = [
  /https?:\/\/([^\s"'`)\\<>]+)/gi, // an absolute URL anywhere, including in JS strings
  /(?:src|href)\s*=\s*["']?\/\/([^\s"'`)\\/<>]+)/gi, // protocol-relative
  /@import\s+(?:url\()?\s*["']?\/\/([^\s"'`)\\/<>]+)/gi,
  /url\(\s*["']?\/\/([^\s"'`)\\/<>]+)/gi,
];
const bad = [];
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path);
    else if (textExt.has(extname(name).toLowerCase())) {
      const text = readFileSync(path, "utf8");
      for (const re of patterns) {
        for (const m of text.matchAll(re)) {
          const host = (m[1] ?? "").split(/[:/]/)[0].toLowerCase();
          if (!allowedHosts.has(host) && !allowedUrls.some((u) => u.test(m[0]))) bad.push(`${path}: ${m[0]}`);
        }
      }
    }
  }
};
walk("dist");
if (bad.length) {
  console.error("external references in dist:\n" + bad.join("\n"));
  process.exit(1);
}
console.log("dist has no external references");
