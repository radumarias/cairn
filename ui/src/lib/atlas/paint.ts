/**
 * Colours source text, a whole file at once. It knows strings, comments, words
 * and little else: enough to read by, quick on long files, and nothing here
 * ever becomes HTML.
 */

/** A run of text, with the class that colours it. */
export type Token = readonly [cls: string | null, text: string];
export type PaintedLine = readonly Token[];

type Language = "rust" | "ts" | "py" | "css" | "md" | "conf";

const words = (s: string) => new Set(s.split(" "));
const KEYWORDS: Partial<Record<Language, Set<string>>> = {
  rust: words("as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self static struct super trait true type unsafe use where while"),
  ts: words(
    "abstract any as async await boolean break case catch class const continue declare default delete do else enum export extends false finally for from function get if implements import in instanceof interface is keyof let new null number of private protected public readonly return satisfies set static string super switch this throw true try type typeof undefined unknown var void while yield never",
  ),
  py: words("and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return self True try while with yield"),
};
const LEAN = words("theorem lemma def structure inductive where by have show fun let in if then else match with example instance class namespace end open import deriving exact intro cases simp rw obtain");

// The groups of each: 1 comment, 2 string, 3 (Rust's raw string marks), 4 meta, 5 number, 6 macro or tag, 7 word.
// A stranger's file is painted too. So no rule goes over the lines or the word it began in again and again:
// the start of a line takes spaces and not line ends, and an attribute or a link ends before the next one.
const RULES: Record<Language, RegExp> = {
  rust: /(\/\/[^\n]*|\/\*[\s\S]*?\*\/)|(b?r(#*)"[\s\S]*?"\3|b?"(?:\\[\s\S]|[^"\\])*"|b?'(?:\\[^'\n]+|[^\\'\n])')|(#!?\[(?:(?!#!?\[)[^[\]]|\[(?:(?!#!?\[)[^\]])*\])*\]|'[a-z_]\w*\b)|(\b\d[\w.]*)|([A-Za-z_]\w*!(?=[\s({[]))|([A-Za-z_]\w*)/g,
  ts: /(\/\/[^\n]*|\/\*[\s\S]*?\*\/|<!--[\s\S]*?-->)|("(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`(?:\\[\s\S]|[^`\\])*`)()|(@\w+|\$[a-z]+\b|\{[#/:@][a-z]+)|(\b\d[\w.]*)|(<\/?[A-Za-z][\w:.-]*)|([A-Za-z_$][\w$]*)/g,
  py: /(#[^\n]*)|([rbf]?"""[\s\S]*?"""|[rbf]?'''[\s\S]*?'''|[rbf]?"(?:\\.|[^"\\\n])*"|[rbf]?'(?:\\.|[^'\\\n])*')()|(@[\w.]+)|(\b\d[\w.]*)|(\b\B)|([A-Za-z_]\w*)/g,
  conf: /((?:^|(?<=\s))#[^\n]*|\\\*[^\n]*|\(\*[\s\S]*?\*\)|--[^\n]*|\/-[\s\S]*?-\/)|("(?:\\.|[^"\\\n])*"|'[^'\n]*')()|(^[ \t]*\[[^\]\n]+\])|(\b\d[\w.]*)|(^[ \t]*(?:-[ \t]+)?[\w."/@-]+(?=[ \t]*[:=](?!=)))|([A-Za-z_]\w*)/gm,
  css: /(\/\*[\s\S]*?\*\/)|("(?:\\.|[^"\\\n])*"|'[^'\n]*')()|(@[\w-]+|--[\w-]+)|(#[0-9a-fA-F]{3,8}\b|\b\d[\w.%]*)|([.#][A-Za-z][\w-]*)|((?<![A-Za-z-])[A-Za-z-]+(?=\s*:))/g,
  md: /(<!--[\s\S]*?-->|^>[^\n]*)|(^```[\s\S]*?^```|`[^`\n]+`)()|(^#{1,6} [^\n]*)|(^[ \t]*(?:[-*]|\d+\.) )|(\*\*[^*\n]+\*\*)|(\]\((?:(?!\]\()[^)\n])*\))/gm,
};

const LANGUAGE: Partial<Record<string, Language>> = {
  rs: "rust",
  ts: "ts",
  tsx: "ts",
  js: "ts",
  jsx: "ts",
  mjs: "ts",
  cjs: "ts",
  svelte: "ts",
  html: "ts",
  py: "py",
  css: "css",
  md: "md",
};
const languageOf = (path: string): Language => LANGUAGE[path.slice(path.lastIndexOf(".") + 1)] ?? "conf";

function wordClass(l: Language, word: string, next: string | undefined, lean: boolean): string | null {
  if (l === "md") return "k-meta";
  if (l === "css") return "k-type";
  if (lean ? LEAN.has(word) : KEYWORDS[l]?.has(word)) return "k-key";
  if (next === "(") return "k-fn";
  return l !== "conf" && /^[A-Z]/.test(word) ? "k-type" : null;
}

export function paint(text: string, path: string): PaintedLine[] {
  const l = languageOf(path);
  const lean = path.endsWith(".lean");
  const rows: Token[][] = [[]];
  const put = (cls: string | null, s: string) =>
    s.split("\n").forEach((part, i) => {
      if (i) rows.push([]);
      if (part) rows.at(-1)!.push([cls, part]);
    });
  let last = 0;
  for (const m of text.matchAll(RULES[l])) {
    if (!m[0]) continue;
    if (m.index > last) put(null, text.slice(last, m.index));
    last = m.index + m[0].length;
    const cls = m[1]
      ? "k-com"
      : m[2] !== undefined
        ? "k-str"
        : m[4]
          ? l === "md"
            ? "k-key"
            : "k-meta"
          : m[5]
            ? "k-num"
            : m[6]
              ? l === "rust"
                ? "k-mac"
                : l === "md"
                  ? "k-fn"
                  : "k-key"
              : m[7]
                ? wordClass(l, m[7], text[last], lean)
                : null;
    put(cls, m[0]);
  }
  put(null, text.slice(last));
  return rows;
}

/** One line on its own: a signature, a quote. */
export const paintLine = (text: string, path: string): PaintedLine => paint(text, path).flat();
