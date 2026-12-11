// The reading list opens in the full-screen path player, whose agreed URL is
// `#/paths?id=<path id>&step=<0-based index>`. A task path may not be served by
// id, so the path is stored first under `cairn.path.<id>` for the player to read.
import type { ChangePrep } from "./api";

/** The player's URL for a path and step; the same string the paths feature builds. */
export function readingHref(id: string, step = 0): string {
  return `#/paths?id=${encodeURIComponent(id)}&step=${step}`;
}

export const pathStorageKey = (id: string): string => `cairn.path.${id}`;

/** Keep the path for the player. Storage can be off or full; the link still works then. */
export function storeReading(reading: ChangePrep["reading"]): void {
  try {
    sessionStorage.setItem(pathStorageKey(reading.id), JSON.stringify(reading));
  } catch {
    /* the player asks the server instead */
  }
}

/** Store the path, then go to the player. */
export function openReading(reading: ChangePrep["reading"], step = 0): void {
  storeReading(reading);
  location.hash = readingHref(reading.id, step);
}
