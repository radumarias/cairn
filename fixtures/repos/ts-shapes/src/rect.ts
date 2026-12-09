import { BaseShape } from "./shape.js";

export class Rect extends BaseShape {
  constructor(
    private w: number,
    private h: number,
  ) {
    super("rect");
  }
  area(): number {
    return this.w * this.h;
  }
}
