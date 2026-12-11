import { expect, it } from "vitest";
import { MAX_CHARS, firstParagraph } from "./readme";

it("takes the first paragraph of prose as plain text", () => {
  const md = [
    "# cairn",
    "",
    "[![CI](https://x/badge.svg)](https://x/actions) ![licence](https://x/l.svg)",
    "",
    "<p align=\"center\"><img src=\"logo.png\"></p>",
    "",
    "Cairn is a **local-first** web app that teaches a developer an",
    "unfamiliar codebase through [guided paths](docs/paths.md) and `graphify`.",
    "",
    "It is built on the local graphify CLI.",
  ].join("\n");
  expect(firstParagraph(md)).toBe(
    "Cairn is a local-first web app that teaches a developer an unfamiliar codebase through guided paths and graphify.",
  );
});

it("skips lists, quotes, tables, rules and code blocks", () => {
  const md = "## Status\n\n- one\n- two\n\n> note\n\n| a | b |\n\n---\n\n```bash\nrm -rf /\n```\n\nPlain _two words_ here.";
  expect(firstParagraph(md)).toBe("Plain two words here.");
});

it("keeps markup as text and is empty without prose", () => {
  expect(firstParagraph("<script>alert(1)</script>")).toBe("");
  expect(firstParagraph("# Title only\n")).toBe("");
  expect(firstParagraph("a <b>bold</b> claim")).toBe("a bold claim");
  expect(firstParagraph("snake_case_name stays")).toBe("snake_case_name stays");
});

it("skips underlined titles, front matter, comments, badges and code", () => {
  expect(firstParagraph("Cairn\n=====\n\nCairn teaches a codebase.")).toBe("Cairn teaches a codebase.");
  expect(firstParagraph("Sub\n---\nText.")).toBe("Text.");
  expect(firstParagraph("---\ntitle: x\n---\n\nAfter front matter.")).toBe("After front matter.");
  expect(firstParagraph("<!--\n  TODO: add badges\n-->\n\nReal intro.")).toBe("Real intro.");
  expect(firstParagraph("[![CI][ci-badge]][ci] [![x](a)](b)\n\nIntro.")).toBe("Intro.");
  expect(firstParagraph("~~~md\n```\nrm -rf /\n~~~\n\nIntro.")).toBe("Intro.");
  expect(firstParagraph("    cargo run\n\nIntro.")).toBe("Intro.");
});

it("keeps prose that uses <, > and spaced asterisks", () => {
  expect(firstParagraph("Works when n < 10 and m > 2.")).toBe("Works when n < 10 and m > 2.");
  expect(firstParagraph("cost is a * b * c, *really*.")).toBe("cost is a * b * c, really.");
  expect(firstParagraph("See ![logo](l.png) [the docs](d) now.")).toBe("See the docs now.");
});

it("skips HTML blocks and tables, and keeps code, dunders and escapes as written", () => {
  expect(firstParagraph('<p align="center">\n<img src="logo.png"\n  alt="Logo" width="200">\n</p>\n\nReal intro.')).toBe("Real intro.");
  expect(firstParagraph('<h1 align="center">\n  <img src="x"/>\n  <br>\n  MyTool\n</h1>\n\nReal intro.')).toBe("Real intro.");
  expect(firstParagraph("---\n\nIntro here.\n\n---\n\nMore.")).toBe("Intro here.");
  expect(firstParagraph("Name | Value\n--- | ---\na | b\n\nIntro.")).toBe("Intro.");
  expect(firstParagraph("Use `Option<T>` and `Vec<u8>` here.")).toBe("Use Option<T> and Vec<u8> here.");
  expect(firstParagraph("Call the __init__ method and __main__.")).toBe("Call the __init__ method and __main__.");
  expect(firstParagraph("Text <!-- hidden --> more.")).toBe("Text more.");
  expect(firstParagraph("Escaped \\*not emphasis\\* &amp; more.")).toBe("Escaped *not emphasis* & more.");
});

it("keeps autolinks, inline tags' text, generics, emphasis words and icons", () => {
  expect(firstParagraph("<https://cairn.dev> is home.")).toBe("https://cairn.dev is home.");
  expect(firstParagraph("<b>Cairn</b> is a tool.")).toBe("Cairn is a tool.");
  expect(firstParagraph("Returns Result<T, E> on failure.")).toBe("Returns Result<T, E> on failure.");
  expect(firstParagraph("Cairn teaches a codebase.\nName | Value\n--- | ---\na | b\n\nLater.")).toBe("Cairn teaches a codebase.");
  expect(firstParagraph("This is _really_ fast.")).toBe("This is really fast.");
  expect(firstParagraph("Icons  here.")).toBe("Icons  here.");
  expect(firstParagraph("Text with \\`not code\\` here.")).toBe("Text with `not code` here.");
  expect(firstParagraph("+++\ntitle = 'x'\n+++\n\nIntro.")).toBe("Intro.");
});

it("strips only real HTML tags and decodes entities and strikethrough", () => {
  expect(firstParagraph("Stores bytes as Vec<u8> in memory.")).toBe("Stores bytes as Vec<u8> in memory.");
  expect(firstParagraph("Use a<b and c>d here.")).toBe("Use a<b and c>d here.");
  expect(firstParagraph("Returns <B>bold</B> text and <IMG SRC=x>.")).toBe("Returns bold text and .");
  expect(firstParagraph("Fast &mdash; &copy; 2024 &#x27;q&#39; &bogus;.")).toBe("Fast \u2014 \u00a9 2024 'q' &bogus;.");
  expect(firstParagraph("This is ~~old~~ new.")).toBe("This is old new.");
});

it("keeps a leading link's text, prose after a comment and parentheses in links", () => {
  expect(firstParagraph("[Cairn](https://cairn.dev)\nteaches a codebase.")).toBe("Cairn teaches a codebase.");
  expect(firstParagraph("<!-- badges -->Cairn teaches a codebase.\n\nMore.")).toBe("Cairn teaches a codebase.");
  expect(firstParagraph("Uses [Leiden](https://en.wikipedia.org/wiki/Leiden_(algorithm)) clustering.")).toBe("Uses Leiden clustering.");
});

it("reads links around code, prose after a long comment and an intro that opens with an icon", () => {
  expect(firstParagraph("Install with [`cargo install cairn`](https://x) today.")).toBe("Install with cargo install cairn today.");
  expect(firstParagraph("A **`foo`** call.")).toBe("A foo call.");
  expect(firstParagraph("<!--\nTODO\n-->Intro here.\n\nMore.")).toBe("Intro here.");
  expect(firstParagraph('<img src="i.svg" height="20"> Cairn teaches a codebase.\n\nMore.')).toBe("Cairn teaches a codebase.");
});

it("reads README.rst, raw HTML blocks, a rule above a note, and caps a long intro", () => {
  expect(firstParagraph("Proj\n====\n\n.. image:: https://ci/badge.svg\n   :target: https://ci\n\nProj does X.")).toBe("Proj does X.");
  expect(firstParagraph("<pre>\n  ____\n\n | __ ) anner\n</pre>\n\nReal intro.")).toBe("Real intro.");
  expect(firstParagraph("---\nNote: this project is in beta.\n\nCairn teaches a codebase.")).toBe("Note: this project is in beta.");
  const long = firstParagraph("word ".repeat(200));
  expect(long.length).toBeLessThanOrEqual(MAX_CHARS + 1);
  expect(long.endsWith("…")).toBe(true);
});
