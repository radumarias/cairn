// Saving a file from the page: no server round trip, the browser downloads what it holds.

/** A file name from a repository name: lower case, letters, digits and dashes. */
export function fileName(base: string, ext: string): string {
  const slug = base.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
  return `${slug || "cairn"}.${ext}`;
}

/** Download `href` (a data or blob URL) under `name`. */
export function saveUrl(href: string, name: string): void {
  const a = document.createElement("a");
  a.href = href;
  a.download = name;
  a.rel = "noopener";
  document.body.append(a);
  a.click();
  a.remove();
}

/** Download text, for the JSON export. */
export function saveText(text: string, name: string, type = "application/json"): void {
  const url = URL.createObjectURL(new Blob([text], { type }));
  saveUrl(url, name);
  // After the click has been handled.
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
