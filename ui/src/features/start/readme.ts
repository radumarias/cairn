/**
 * The README's first paragraph of prose as plain text, for Start here (#73).
 *
 * Front matter, headings (`#` and underlined), badges, images, HTML and its
 * comments, lists, tables, quotes, rules and code blocks (fenced or
 * indented) are skipped; links keep their text, and emphasis and code marks
 * are dropped. The result is shown as text, never as HTML. Empty when the
 * README has no paragraph of prose.
 */
export function firstParagraph(markdown: string): string {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  let i = 0;
  // YAML front matter at the very top: `---`, then `key:` lines, then `---`.
  if (lines[0]?.trim() === "---" && /^[\w-]+\s*:/.test(lines[1] ?? "")) {
    const end = lines.findIndex((l, k) => k > 0 && /^(---|\.\.\.)$/.test(l.trim()));
    if (end > 0) i = end + 1;
  }
  let fence: string | null = null;
  let comment = false;
  // Inside an HTML block or a table: skipped up to the next blank line.
  let block = false;
  const paragraph: string[] = [];
  for (; i < lines.length; i++) {
    const raw = lines[i]!;
    const line = raw.trim();
    if (comment) {
      if (line.includes("-->")) comment = false;
      continue;
    }
    if (fence !== null) {
      // Only the same marker, at least as long, closes the block.
      if (line.startsWith(fence) && line.replace(/[`~]/g, "") === "") fence = null;
      continue;
    }
    const open = /^(`{3,}|~{3,})/.exec(line);
    if (open) {
      if (paragraph.length) break;
      fence = open[1]!;
      continue;
    }
    if (line.startsWith("<!--")) {
      if (paragraph.length) break;
      comment = !line.includes("-->", 4);
      continue;
    }
    if (line === "") {
      if (paragraph.length) break;
      block = false;
      continue;
    }
    if (block) continue;
    // A table's delimiter row: the line above was its header, not prose.
    if (/\|/.test(line) && /^\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)+\|?$/.test(line)) {
      paragraph.length = 0;
      block = true;
      continue;
    }
    // A line of `=` or `-` under text makes that text a heading.
    if (paragraph.length && /^(=+|-+)$/.test(line)) {
      paragraph.length = 0;
      continue;
    }
    // Before a paragraph: indented code, and lines of only images and links
    // (a row of badges).
    if (!paragraph.length && /^( {4}|\t)/.test(raw)) continue;
    if (!paragraph.length && !/[\p{L}\p{N}]/u.test(line.replace(IMAGE, "").replace(LINK, ""))) continue;
    if (/^<\/?[A-Za-z]/.test(line)) {
      if (paragraph.length) break;
      block = true;
      continue;
    }
    if (skipped(line)) {
      if (paragraph.length) break;
      continue;
    }
    paragraph.push(line);
  }
  const text = plain(paragraph.join(" "));
  return /[\p{L}\p{N}]/u.test(text) ? text : "";
}

const IMAGE = /!\[[^\]]*\](\([^)]*\)|\[[^\]]*\])/g;
const LINK = /\[([^\]]*)\](\([^)]*\)|\[[^\]]*\])/g;

/** Lines that are not prose: headings, HTML, lists, quotes, tables, rules, badges. */
function skipped(line: string): boolean {
  return (
    /^#{1,6}(\s|$)/.test(line) ||
    /^([-*+]|\d+[.)])\s/.test(line) ||
    /^>/.test(line) ||
    /^\|/.test(line) ||
    /^([-*_=])\1{2,}$/.test(line.replace(/\s/g, "")) ||
    /^\[[^\]]+\]:\s/.test(line)
  );
}

const ESCAPED = /\\([\\`*_{}[\]()#+\-.!<>|~])/g;
const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " ", "#39": "'" };

/** Inline Markdown to plain text. Code spans keep their text as written. */
function plain(text: string): string {
  // Escaped characters outside code spans are kept aside, as private-use
  // characters, so no rule reads them as markup.
  const kept: string[] = [];
  const keep = (c: string) => String.fromCharCode(0xe000 + kept.push(c) - 1);
  return text
    .split(/(`[^`]+`)/)
    .map((part, i) => (i % 2 ? part.slice(1, -1) : prose(part.replace(ESCAPED, (_, c: string) => keep(c)))))
    .join("")
    .replace(/[\ue000-\uf8ff]/g, (c) => kept[c.charCodeAt(0) - 0xe000] ?? "")
    .replace(/\s+/g, " ")
    .trim();
}

/** Inline Markdown outside code spans to plain text. */
function prose(text: string): string {
  return text
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(IMAGE, "")
    .replace(LINK, "$1")
    .replace(/<\/?[A-Za-z][^>]*>/g, "")
    // `__init__` is a name, not emphasis: underscores around one word stay.
    .replace(/(^|[^\p{L}\p{N}])(\*\*|__)(?=\S)(.+?)(?<=\S)\2(?![\p{L}\p{N}])/gu, (all, pre: string, mark: string, inner: string) =>
      mark === "__" && /^\w+$/.test(inner) ? all : pre + inner,
    )
    .replace(/(^|[^\p{L}\p{N}*_])([*_])(?=\S)(.+?)(?<=\S)\2(?![\p{L}\p{N}])/gu, (all, pre: string, mark: string, inner: string) =>
      mark === "_" && /^\w+$/.test(inner) ? all : pre + inner,
    )
    .replace(/&(amp|lt|gt|quot|apos|nbsp|#39);/g, (_, e: string) => ENTITIES[e] ?? "");
}
