// Runs the canvas layout off the main thread for large levels.
import { layoutLevel, type LayoutInput } from "./layout";

self.onmessage = (e: MessageEvent<{ id: number; input: LayoutInput }>) => {
  const { id, input } = e.data;
  try {
    self.postMessage({ id, result: layoutLevel(input) });
  } catch (err) {
    self.postMessage({ id, error: err instanceof Error ? err.message : String(err) });
  }
};
