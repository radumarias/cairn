export interface Shape {
  name: string;
  area(): number;
}

export abstract class BaseShape implements Shape {
  constructor(public name: string) {}
  abstract area(): number;
  describe(): string {
    return `${this.name}: ${this.area().toFixed(2)}`;
  }
}
