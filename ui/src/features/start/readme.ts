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
  // YAML front matter at the very top.
  if (lines[0]?.trim() === "---") {
    const end = lines.findIndex((l, k) => k > 0 && /^(---|\.\.\.)$/.test(l.trim()));
    if (end > 0) i = end + 1;
  }
  let fence: string | null = null;
  let comment = false;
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
    /^<\/?[A-Za-z]/.test(line) ||
    /^([-*+]|\d+[.)])\s/.test(line) ||
    /^>/.test(line) ||
    /^\|/.test(line) ||
    /^([-*_=])\1{2,}$/.test(line.replace(/\s/g, "")) ||
    /^\[[^\]]+\]:\s/.test(line)
  );
}

/** Inline Markdown to plain text. */
function plain(text: string): string {
  return text
    .replace(IMAGE, "")
    .replace(LINK, "$1")
    .replace(/<\/?[A-Za-z][^>]*>/g, "")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/(\*\*|__)(?=\S)(.+?)(?<=\S)\1/g, "$2")
    .replace(/(^|[^\p{L}\p{N}*_])([*_])(?=\S)(.+?)(?<=\S)\2(?![\p{L}\p{N}])/gu, "$1$3")
    .replace(/\s+/g, " ")
    .trim();
}
