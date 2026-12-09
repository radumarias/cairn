import { javascript } from "@codemirror/lang-javascript";
import { python } from "@codemirror/lang-python";
import { rust } from "@codemirror/lang-rust";
import type { Extension } from "@codemirror/state";

/** A place in the repository, as the API spells it (`Citation` in openapi.yaml). */
export interface Citation {
  file: string;
  line: number;
}

/** The syntax highlighting for a file name, or none when the extension is not known. */
export function languageFor(file: string): Extension {
  const ext = file.slice(file.lastIndexOf(".") + 1).toLowerCase();
  switch (ext) {
    case "rs":
      return rust();
    case "py":
      return python();
    case "ts":
    case "tsx":
      return javascript({ typescript: true, jsx: ext === "tsx" });
    case "js":
    case "jsx":
    case "mjs":
    case "cjs":
      return javascript({ jsx: ext === "jsx" });
    default:
      return [];
  }
}
