import { HighlightStyle } from "@codemirror/language";
import { tags as t } from "@lezer/highlight";

/**
 * Syntax colours for CodeMirror, read from the theme's `--syn-*` tokens, so the
 * code view follows the dark and light themes without rebuilding the editor.
 */
export const codeHighlightStyle = HighlightStyle.define([
  { tag: [t.keyword, t.controlKeyword, t.moduleKeyword, t.operatorKeyword, t.modifier, t.self], color: "var(--syn-keyword)" },
  { tag: [t.function(t.variableName), t.function(t.propertyName), t.definition(t.function(t.variableName))], color: "var(--syn-fn)" },
  { tag: [t.typeName, t.className, t.namespace, t.definition(t.typeName)], color: "var(--syn-type)" },
  { tag: [t.string, t.special(t.string), t.character, t.regexp], color: "var(--syn-string)" },
  { tag: [t.number, t.bool, t.null, t.atom], color: "var(--syn-number)" },
  { tag: [t.comment, t.lineComment, t.blockComment, t.docComment], color: "var(--syn-comment)", fontStyle: "italic" },
  { tag: [t.macroName, t.special(t.variableName)], color: "var(--syn-macro)" },
  { tag: [t.meta, t.attributeName, t.annotation, t.labelName], color: "var(--syn-meta)" },
  { tag: t.invalid, color: "var(--syn-invalid)" },
]);
