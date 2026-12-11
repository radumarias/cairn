import { expect, it } from "vitest";
import { firstParagraph } from "./readme";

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
  const md = "## Status\n\n- one\n- two\n\n> note\n\n| a | b |\n\n---\n\n```bash\nrm -rf /\n```\n\nPlain _words_ here.";
  expect(firstParagraph(md)).toBe("Plain words here.");
});

it("keeps markup as text and is empty without prose", () => {
  expect(firstParagraph("<script>alert(1)</script>")).toBe("");
  expect(firstParagraph("# Title only\n")).toBe("");
  expect(firstParagraph("a <b>bold</b> claim")).toBe("a bold claim");
  expect(firstParagraph("snake_case_name stays")).toBe("snake_case_name stays");
});
