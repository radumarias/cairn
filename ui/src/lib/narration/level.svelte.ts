import type { Schemas } from "../../api/client";

export type ReaderLevel = Schemas["ReaderLevel"];
export const READER_LEVELS: readonly ReaderLevel[] = ["beginner", "intermediate", "expert"];
const KEY = "cairn.readerLevel";

function load(): ReaderLevel {
  try {
    const v = localStorage.getItem(KEY);
    if (v && (READER_LEVELS as readonly string[]).includes(v)) return v as ReaderLevel;
  } catch {
    /* storage unavailable: the default holds */
  }
  return "intermediate";
}

class LevelStore {
  value = $state<ReaderLevel>(load());
  set(level: ReaderLevel): void {
    this.value = level;
    try {
      localStorage.setItem(KEY, level);
    } catch {
      /* the choice holds for this page only */
    }
  }
}

/** The reader level every narration slot asks for. Kept in this browser; changed in Settings. */
export const readerLevel = new LevelStore();
