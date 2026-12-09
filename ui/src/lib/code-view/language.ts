import { javascript } from "@codemirror/lang-javascript";
import { python } from "@codemirror/lang-python";
import { rust } from "@codemirror/lang-rust";
import type { Extension } from "@codemirror/state";

/** The syntax highlighting for a file name, or none when the extension is not known. */
export function languageFor(file: string): Extension {
  const dot = file.lastIndexOf(".");
  if (dot < 0) return [];
  const ext = file.slice(dot + 1).toLowerCase();
  switch (ext) {
    case "rs":
      return rust();
    case "py":
    case "pyi":
      return python();
    case "ts":
    case "mts":
    case "cts":
    case "tsx":
      return javascript({ typescript: true, jsx: ext === "tsx" });
    case "js":
    case "jsx":
    case "mjs":
    case "cjs":
      return javascript({ jsx: true });
    default:
      return [];
  }
}
