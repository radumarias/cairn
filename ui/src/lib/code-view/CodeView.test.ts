import { fireEvent, render } from "@testing-library/svelte";
import { expect, it, vi } from "vitest";
import src from "../../../../fixtures/api/getSource.json";
import { CodeView } from ".";

const props = { text: src.text, file: src.file, firstLine: src.span.start };

it("shows the text with file line numbers and highlights the range", () => {
  const { container } = render(CodeView, { ...props, highlight: { start: 13, end: 14 } });
  const lines = [...container.querySelectorAll(".cm-line")];
  expect(lines.length).toBe(10);
  expect(container.querySelector(".cm-gutters")?.textContent).toContain("12");
  const hl = [...container.querySelectorAll(".cm-hl-line")].map((l) => l.textContent);
  expect(hl).toHaveLength(2);
  expect(hl[0]).toContain("pub fn route");
});

it("cites file and line when a line is clicked", async () => {
  const oncite = vi.fn();
  const { container } = render(CodeView, { ...props, oncite });
  await fireEvent.click(container.querySelectorAll(".cm-line")[1]!);
  expect(oncite).toHaveBeenCalledWith({ file: "src/router.rs", line: 13 });
});

it("renders repository text as plain text, never as HTML", () => {
  const { container } = render(CodeView, { text: '<img src=x onerror="alert(1)">', file: "a.txt" });
  expect(container.querySelector("img")).toBeNull();
  expect(container.querySelector(".cm-line")?.textContent).toBe('<img src=x onerror="alert(1)">');
});
