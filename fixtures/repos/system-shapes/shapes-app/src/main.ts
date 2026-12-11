import { Circle, totalArea } from "shapes-lib";

export function report(): string {
  const c = new Circle(2);
  const single = c.area();
  const all = totalArea([c, new Circle(1)]);
  return `circle ${single.toFixed(2)}, total ${all.toFixed(2)}`;
}
