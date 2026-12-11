/**
 * The README's first paragraph of prose as plain text, for Start here (#73).
 *
 * Headings, badges, images, HTML, lists, tables, quotes, rules and code
 * blocks are skipped; links keep their text, and emphasis and code marks are
 * dropped. The result is shown as text, never as HTML. Empty when the README
 * has no paragraph of prose.
 */
export function firstParagraph(markdown: string): string {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  let fenced = false;
  const paragraph: string[] = [];
  for (const raw of lines) {
    const line = raw.trim();
    if (/^(```|~~~)/.test(line)) {
      fenced = !fenced;
      continue;
    }
    if (fenced) continue;
    if (line === "") {
      if (paragraph.length) break;
      continue;
    }
    if (skipped(line)) {
      if (paragraph.length) break;
      continue;
    }
    paragraph.push(line);
  }
  const text = plain(paragraph.join(" "));
  // A paragraph of only badges or links leaves nothing to read.
  return /[\p{L}\p{N}]/u.test(text) ? text : "";
}

/** Lines that are not prose: headings, HTML, lists, quotes, tables, rules, images. */
function skipped(line: string): boolean {
  return (
    /^#{1,6}(\s|$)/.test(line) ||
    /^</.test(line) ||
    /^([-*+]|\d+[.)])\s/.test(line) ||
    /^>/.test(line) ||
    /^\|/.test(line) ||
    /^([-*_=])\1{2,}$/.test(line.replace(/\s/g, "")) ||
    /^(\[?!\[[^\]]*\]\([^)]*\)\]?(\([^)]*\))?\s*)+$/.test(line) ||
    /^\[[^\]]+\]:\s/.test(line)
  );
}

/** Inline Markdown to plain text. */
function plain(text: string): string {
  return text
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\[[^\]]*\]/g, "$1")
    .replace(/<[^>]+>/g, "")
    .replace(/`([^`]+)`/g, "$1")
    .replace(/(\*\*|__)(.+?)\1/g, "$2")
    .replace(/(^|[^\p{L}\p{N}])[*_]([^*_]+)[*_](?=$|[^\p{L}\p{N}])/gu, "$1$2")
    .replace(/\s+/g, " ")
    .trim();
}
