import { Rect } from "../src/rect.js";
import { totalArea } from "../src/total.js";

export function testTotalArea(): void {
  if (totalArea([new Rect(2, 3), new Rect(1, 1)]) !== 7) {
    throw new Error("totalArea is wrong");
  }
}
