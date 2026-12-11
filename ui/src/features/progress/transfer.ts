// Progress as a file: the name of the download, the save, and what an import file says about itself.
import type { Schemas } from "../../api/client";

export type ProgressExport = Schemas["ProgressExport"];

/** The most the server takes, for Import and for the team view alike. */
export const MAX_BYTES = 4 * 1024 * 1024;

export const NAME_KEY = "cairn.progress.name";

export function rememberedName(): string {
  try {
    return localStorage.getItem(NAME_KEY) ?? "";
  } catch {
    return "";
  }
}

export function rememberName(name: string): void {
  try {
    localStorage.setItem(NAME_KEY, name);
  } catch {
    /* a browser that keeps nothing just asks again */
  }
}

/** `cairn-progress-<name>.json`, with the name cut down to what every file system takes. */
export function exportFileName(name: string): string {
  const safe = name
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^[-.]+|[-.]+$/g, "")
    .slice(0, 64);
  return safe ? `cairn-progress-${safe}.json` : "cairn-progress.json";
}

/** Hand `text` to the browser as a download. Nothing is sent anywhere. */
export function downloadFile(filename: string, text: string): void {
  const url = URL.createObjectURL(new Blob([text], { type: "application/json" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

/** "4 records: 2 read, 1 stale". */
export function countsLine(records: ProgressExport["progress"]): string {
  const by = new Map<string, number>();
  for (const r of records) by.set(r.state, (by.get(r.state) ?? 0) + 1);
  const parts = ["read", "passed", "failed", "stale"].filter((s) => by.has(s)).map((s) => `${by.get(s)} ${s}`);
  const n = records.length;
  return `${n} ${n === 1 ? "record" : "records"}${parts.length ? `: ${parts.join(", ")}` : ""}`;
}

export interface ImportPreview {
  /** What to post: the file as it is. */
  body: ProgressExport;
  learner: string;
  exportedOn: string;
  records: number;
}

/** Read a chosen file's text; throws a sentence for the reader when it cannot be one of ours. */
export function previewImport(text: string, bytes: number): ImportPreview {
  if (bytes > MAX_BYTES) throw new Error("This file is larger than 4 MiB, which is more than Cairn reads.");
  let doc: unknown;
  try {
    doc = JSON.parse(text);
  } catch {
    throw new Error("This file is not JSON, so it is not a progress file.");
  }
  const o = doc as Partial<Record<keyof ProgressExport, unknown>> | null;
  if (!o || typeof o !== "object" || !Array.isArray(o.progress)) {
    throw new Error("This file is not a progress file: it has no list of records.");
  }
  return {
    body: doc as ProgressExport,
    learner: typeof o.learner === "string" ? o.learner : "",
    exportedOn: typeof o.exported_on === "string" ? o.exported_on : "",
    records: o.progress.length,
  };
}
