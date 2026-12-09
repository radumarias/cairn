// The built app must not reach a third-party host at runtime: fail if dist/
// references an external URL from a src, href, @import or url().
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const external = [
  /\b(?:src|href)\s*=\s*["']?(?:https?:)?\/\//gi,
  /@import\s+(?:url\()?["']?(?:https?:)?\/\//gi,
  /url\(\s*["']?(?:https?:)?\/\//gi,
];
const bad = [];
const walk = (dir) => {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path);
    else if (/\.(html|css)$/.test(name)) {
      const text = readFileSync(path, "utf8");
      for (const re of external) if (re.test(text)) bad.push(`${path}: ${re}`);
    }
  }
};
walk("dist");
if (bad.length) {
  console.error("external references in dist:\n" + bad.join("\n"));
  process.exit(1);
}
console.log("dist has no external references");
