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
  // Front matter at the very top: YAML (`---`, `key:` lines, `---`) or
  // TOML (`+++`, `key =` lines, `+++`).
  const fm = lines[0]?.trim();
  if ((fm === "---" && /^[\w-]+\s*:/.test(lines[1] ?? "")) || (fm === "+++" && /^[\w-]+\s*=/.test(lines[1] ?? ""))) {
    const end = lines.findIndex((l, k) => k > 0 && (fm === "+++" ? /^\+\+\+$/ : /^(---|\.\.\.)$/).test(l.trim()));
    // Front matter has no blank line; a rule above a note is no front matter.
    if (end > 0 && lines.slice(1, end).every((l) => l.trim() !== "")) i = end + 1;
  }
  // Inside <pre>, <script>, <style> or <textarea>: skipped up to its closing tag.
  let rawTag: string | null = null;
  let fence: string | null = null;
  let comment = false;
  // Inside an HTML block or a table: skipped up to the next blank line.
  let block = false;
  const paragraph: string[] = [];
  for (; i < lines.length; i++) {
    const raw = lines[i]!;
    const line = raw.trim();
    if (rawTag !== null) {
      if (line.toLowerCase().includes(`</${rawTag}`)) rawTag = null;
      continue;
    }
    if (comment) {
      const end = line.indexOf("-->");
      if (end < 0) continue;
      comment = false;
      // What follows the comment on its closing line is read as the line.
      const rest = line.slice(end + 3).trim();
      if (rest) {
        lines[i] = rest;
        i--;
      }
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
      const end = line.indexOf("-->", 4);
      if (end < 0) {
        if (paragraph.length) break;
        comment = true;
        continue;
      }
      // A comment closed on its line: what follows it is read as the line.
      const rest = line.slice(end + 3).trim();
      if (!rest) {
        if (paragraph.length) break;
        continue;
      }
      lines[i] = rest;
      i--;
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
      paragraph.pop();
      if (paragraph.length) break;
      block = true;
      continue;
    }
    // A line of `=` or `-` under text makes that text a heading.
    if (paragraph.length && /^(=+|-+)$/.test(line)) {
      paragraph.length = 0;
      continue;
    }
    // Before a paragraph: indented code, and lines of only images (a row of
    // badges, linked or not).
    if (!paragraph.length && /^( {4}|\t)/.test(raw)) continue;
    if (!paragraph.length && !/[\p{L}\p{N}]/u.test(line.replace(IMAGE, "").replace(LINK, "$1"))) continue;
    if (htmlBlock(line)) {
      if (paragraph.length) break;
      const tag = /^<(pre|script|style|textarea)\b/i.exec(line)?.[1]?.toLowerCase();
      if (tag && !line.toLowerCase().includes(`</${tag}`)) rawTag = tag;
      else block = true;
      continue;
    }
    // reStructuredText (README.rst): a directive or comment (`.. image::`)
    // and its indented lines, and a field (`:target:`).
    if (/^\.\.(\s|$)/.test(line) || /^:[\w-]+:(\s|$)/.test(line)) {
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
  if (!/[\p{L}\p{N}]/u.test(text)) return "";
  // A long first paragraph would push the areas off the first screen.
  if (text.length <= MAX_CHARS) return text;
  const cut = text.slice(0, MAX_CHARS);
  return `${cut.slice(0, Math.max(cut.lastIndexOf(" "), MAX_CHARS / 2)).trimEnd()}\u2026`;
}

/** The longest intro shown: about four lines of the Start page. */
export const MAX_CHARS = 400;

/** A line that starts an HTML block: a block-level tag, or tags alone on the line. */
function htmlBlock(line: string): boolean {
  return (
    /^<\/?(address|article|aside|blockquote|center|details|div|dl|figure|footer|h[1-6]|header|hr|nav|ol|p|pre|script|section|style|summary|table|textarea|ul)(\s|\/?>|$)/i.test(line) ||
    /^(<\/?[a-z][a-z0-9-]*(\s[^<>]*)?\/?>\s*)+$/i.test(line)
  );
}

// A link target may hold one level of parentheses (`wiki/Leiden_(algorithm)`).
const IMAGE = /!\[[^\]]*\](\((?:[^()]|\([^()]*\))*\)|\[[^\]]*\])/g;
const LINK = /\[([^\]]*)\](\((?:[^()]|\([^()]*\))*\)|\[[^\]]*\])/g;

/** Lines that are not prose: headings, lists, quotes, tables, rules, link definitions. */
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
const ENTITIES: Record<string, string> = {
  amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: " ",
  mdash: "\u2014", ndash: "\u2013", hellip: "\u2026", copy: "\u00a9", reg: "\u00ae", trade: "\u2122",
};

/** The character an HTML entity names: numeric, or one of the common names. */
function entity(e: string): string | undefined {
  const code = /^#x/i.test(e) ? parseInt(e.slice(2), 16) : e.startsWith("#") ? parseInt(e.slice(1), 10) : NaN;
  if (!Number.isNaN(code)) return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : undefined;
  return ENTITIES[e.toLowerCase()];
}

const INLINE_TAGS = "a|abbr|b|big|br|cite|code|del|dfn|em|font|i|img|ins|kbd|mark|picture|q|s|samp|small|source|span|strike|strong|sub|sup|tt|u|var|wbr";
const BLOCK_TAGS =
  "address|article|aside|blockquote|center|details|div|dl|dd|dt|figure|figcaption|footer|h[1-6]|header|hr|li|nav|ol|p|pre|script|section|style|summary|table|tbody|td|textarea|th|thead|tr|ul";
/** An HTML tag of a known element, any case; an opening one is not glued to a word (`a<b`). */
const NAMES = `(?:${INLINE_TAGS}|${BLOCK_TAGS})`;
const TAG = new RegExp(`(?<!\\w)<${NAMES}(?:\\s[^<>]*)?/?>|</${NAMES}\\s*>`, "gi");

/** Inline Markdown to plain text. Code spans keep their text as written. */
function plain(text: string): string {
  // Escaped characters are kept aside, as private-use characters, so no rule
  // reads them as markup. In a README that uses such characters itself the
  // escapes are only unescaped, and may then be read as markup.
  const kept: string[] = [];
  const own = /[\ue000-\uf8ff]/.test(text);
  const keep = (_: string, c: string) => (own ? c : String.fromCharCode(0xe000 + kept.push(c) - 1));
  // Code spans are kept aside the same way, so a link or emphasis around one
  // is still read as markup while their own text stays as written.
  const marked = text
    .replace(/\\`/g, (m) => keep(m, "`"))
    .split(/(`[^`]+`)/)
    .map((part, i) => (i % 2 ? keep(part, part.slice(1, -1)) : part.replace(ESCAPED, keep)))
    .join("");
  return prose(marked)
    .replace(/[\ue000-\uf8ff]/g, (c) => (own ? c : (kept[c.charCodeAt(0) - 0xe000] ?? c)))
    .replace(/\s+/g, " ")
    .trim();
}

/** Inline Markdown, code spans set aside, to plain text. */
function prose(text: string): string {
  return text
    .replace(/<!--[\s\S]*?-->/g, "")
    .replace(IMAGE, "")
    .replace(LINK, "$1")
    // Autolinks keep their address; HTML tags go, by name, so `Vec<u8>` and
    // `Result<T, E>` are no tags.
    .replace(/<((?:[a-z][a-z0-9+.-]*:|[^\s@<>]+@)[^\s<>]*)>/gi, "$1")
    .replace(TAG, "")
    .replace(/~~(?=\S)(.+?)(?<=\S)~~/g, "$1")
    // `__init__` is a name, not emphasis: underscores around one word stay.
    .replace(/(^|[^\p{L}\p{N}])(\*\*|__)(?=\S)(.+?)(?<=\S)\2(?![\p{L}\p{N}])/gu, (all, pre: string, mark: string, inner: string) =>
      mark === "__" && /^\w+$/.test(inner) ? all : pre + inner,
    )
    .replace(/(^|[^\p{L}\p{N}*_])([*_])(?!\2)(?=\S)(.+?)(?<=[^\s*_])\2(?![\p{L}\p{N}*_])/gu, "$1$3")
    .replace(/&(#x[0-9a-f]+|#\d+|[a-z]+);/gi, (all, e: string) => entity(e) ?? all);
}
