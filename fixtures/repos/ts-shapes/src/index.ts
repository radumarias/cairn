import { Circle } from "./circle.js";
import { Rect } from "./rect.js";
import { totalArea } from "./total.js";

export function report(): string {
  const shapes = [new Circle(1), new Rect(2, 3)];
  return `total ${totalArea(shapes).toFixed(2)}`;
}
