import { BaseShape } from "./shape.js";

export class Circle extends BaseShape {
  constructor(private radius: number) {
    super("circle");
  }
  area(): number {
    return Math.PI * this.radius ** 2;
  }
}
