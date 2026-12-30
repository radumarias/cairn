import "@testing-library/jest-dom/vitest";

// jsdom has no layout: Svelte Flow (the card canvas) needs these to mount.
if (typeof globalThis.ResizeObserver === "undefined") {
  globalThis.ResizeObserver = class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
}
if (typeof globalThis.DOMMatrixReadOnly === "undefined") {
  globalThis.DOMMatrixReadOnly = class {
    m22: number;
    constructor(transform?: string) {
      const scale = /scale\(([\d.]+)/.exec(transform ?? "");
      this.m22 = scale ? Number(scale[1]) : 1;
    }
  } as unknown as typeof DOMMatrixReadOnly;
}
// Nor does it scroll.
Element.prototype.scrollTo ??= () => {};
Element.prototype.scrollIntoView ??= () => {};
// Nor does it know how a dialog opens and closes.
HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
  this.open = true;
};
HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) {
  if (!this.open) return;
  this.open = false;
  this.dispatchEvent(new Event("close"));
};
