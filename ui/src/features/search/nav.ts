/** Where opening a symbol goes. T15 owns the `#/node` route. */
export function nodeHref(id: string): string {
  return `#/node?id=${encodeURIComponent(id)}`;
}

export function openNode(id: string): void {
  location.hash = nodeHref(id);
}
