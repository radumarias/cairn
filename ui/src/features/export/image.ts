// PNG and SVG of the canvas as it is on screen: the cards, edges and level header
// the reader sees. The minimap and the zoom buttons are tools, not part of the picture.
import { toPng, toSvg } from "html-to-image";

export type ImageFormat = "png" | "svg";

/** The element the picture is taken of: the card canvas. */
export function canvasElement(root: ParentNode = document): HTMLElement | null {
  return root.querySelector<HTMLElement>('[data-testid="card-canvas"]');
}

/** Leave out the minimap and the zoom buttons. */
export function keep(node: Node): boolean {
  if (!(node instanceof Element)) return true;
  if (node.matches(".svelte-flow__minimap, .svelte-flow__controls, .svelte-flow__attribution")) return false;
  // The canvas's own zoom buttons sit in a panel of their own.
  return !(node.classList.contains("svelte-flow__panel") && node.querySelector(".zoom"));
}

/** The canvas as a data URL, in the colours of the current theme. */
export async function canvasImage(el: HTMLElement, format: ImageFormat): Promise<string> {
  // The theme's own background: the canvas element itself paints none.
  const backgroundColor = getComputedStyle(document.documentElement).getPropertyValue("--bg").trim() || undefined;
  const options = { backgroundColor, filter: keep, skipFonts: true, pixelRatio: format === "png" ? 2 : 1, cacheBust: false };
  return format === "png" ? toPng(el, options) : toSvg(el, options);
}
