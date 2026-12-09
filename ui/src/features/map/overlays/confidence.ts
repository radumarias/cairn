// Edge confidence: colour each edge by the weakest confidence among the links it
// stands for, and fade the extracted ones so the uncertain edges stand out.
import type { Confidence } from "../model";
import { defineOverlay } from "../style";

export const CONFIDENCE_COLORS: Record<Confidence, string> = {
  EXTRACTED: "#16a34a",
  INFERRED: "#d97706",
  AMBIGUOUS: "#dc2626",
};

export default defineOverlay({
  id: "confidence",
  label: "Edge confidence",
  description: "Colours edges by how graphify found them: read from the syntax, inferred, or ambiguous.",
  legend: [
    { label: "Extracted", color: CONFIDENCE_COLORS.EXTRACTED, shape: "straight" },
    { label: "Inferred", color: CONFIDENCE_COLORS.INFERRED, shape: "curved" },
    { label: "Ambiguous", color: CONFIDENCE_COLORS.AMBIGUOUS, shape: "curved", arrow: false },
  ],
  edge: (e, base) => ({
    color: CONFIDENCE_COLORS[e.confidence],
    opacity: e.confidence === "EXTRACTED" ? 0.35 : 1,
    size: e.confidence === "EXTRACTED" ? base.size : base.size + 1,
  }),
});
