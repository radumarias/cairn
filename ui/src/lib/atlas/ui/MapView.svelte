<script lang="ts" module>
  /** A numbered label on the map. */
  export interface MapPin {
    file: number;
    n: number;
    label?: string;
  }
</script>

<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { theme } from "../../theme";
  import { aimAt, between, hitAt, wholeMap, zoomed, type Aim, type Camera, type Hit } from "../camera";
  import type { Codebase } from "../codebase";
  import { calm } from "../keys";
  import { ageName, kindName, levelName, plural } from "../labels";
  import { fileKey, lamp, paintLamp } from "../lamp.svelte";
  import { layoutKey, layoutOf } from "../layout";
  import { ageOf } from "../links";
  import { drawMap, type Scene } from "../scene";
  import Cat from "./Cat.svelte";
  import FileName from "./FileName.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    cb: Codebase;
    scene: Scene;
    /** Where to look. A new one moves the view. */
    aim?: Aim | null;
    pins?: readonly MapPin[];
    /** A press on a file, a symbol or a layer; on nothing, `null`; on a label, with its number. */
    onpick?: (hit: Hit | null, pin?: number) => void;
    label?: string;
    /** More buttons beside the zoom. */
    corner?: Snippet;
    /** How much of the lower edge something else covers. */
    inset?: number;
  }
  let { cb, scene, aim = null, pins = [], onpick, label, corner, inset = 0 }: Props = $props();

  let canvas = $state<HTMLCanvasElement>();
  let labels = $state<HTMLElement>();
  let wrap = $state<HTMLElement>();
  let w = $state(0);
  let h = $state(0);
  /** What the pointer is over, and where, for the tip. */
  let tip = $state<{ hit: Hit; x: number; y: number } | null>(null);

  const size = $derived({ w, h });
  const shape = $derived(w ? layoutKey(scene.symbols, size) : "");
  const layout = $derived(shape ? untrack(() => layoutOf(cb, scene.symbols, size)) : null);

  // The view is no state: it changes with each frame of a drag, and only the canvas needs it.
  let camera: Camera | null = null;
  let over: Hit | null = null;
  let frame = 0;
  let moving = 0;

  function paint() {
    frame ||= requestAnimationFrame(() => {
      frame = 0;
      if (!camera || !canvas || !layout || !w || !h) return;
      const lit = lamp.file === null ? over : { type: "file" as const, i: lamp.file, lamp: true };
      drawMap(canvas, labels ?? null, cb, layout, size, camera, scene, lit);
    });
  }

  function move(to: Camera, ms = 520) {
    cancelAnimationFrame(moving);
    const from = camera;
    if (!from || !ms || calm() || document.hidden) {
      camera = to;
      return paint();
    }
    const start = performance.now();
    const stage = size;
    const step = (now: number) => {
      const t = Math.min(1, Math.max(0, (now - start) / ms));
      camera = t < 1 ? between(from, to, stage, t) : to;
      paint();
      if (t < 1) moving = requestAnimationFrame(step);
    };
    moving = requestAnimationFrame(step);
  }

  function zoom(by: number, ms = 0, px?: number, py?: number) {
    if (camera && layout) move(zoomed(layout, size, camera, by, px, py), ms);
  }
  const whole = () => layout && move(wholeMap(layout, size, inset));

  // One pixel of the canvas for each of the screen.
  $effect(() => {
    if (!canvas || !w || !h) return;
    const d = Math.min(3, devicePixelRatio || 1);
    canvas.width = Math.round(w * d);
    canvas.height = Math.round(h * d);
    untrack(paint);
  });

  // The view follows the lesson. In another size, or on another map, it is there at once.
  const target = $derived(JSON.stringify([aim, inset]));
  let last = "";
  $effect(() => {
    void target;
    if (!layout || !w || !h) return;
    const stage = `${shape} ${w} ${h}`;
    const jump = last !== stage;
    last = stage;
    const to = aimAt(layout, size, untrack(() => aim), untrack(() => inset));
    untrack(() => move(to, jump ? 0 : 520));
  });

  $effect(() => {
    void [scene, pins, lamp.file, theme.resolved, cb];
    untrack(paint);
  });
  // A pin in the text and its label on the map light each other up, also when the labels were drawn after.
  $effect(() => {
    void pins;
    untrack(paintLamp);
  });
  $effect(() => {
    // Names are measured in the page's font, once that is there.
    void document.fonts?.ready.then(paint);
    return () => {
      cancelAnimationFrame(moving);
      cancelAnimationFrame(frame);
    };
  });

  // ---- the pointer

  let fingers: { id: number; at: [number, number] }[] = [];
  let pressed: [number, number] = [0, 0];
  let dragged = false;

  const at = (e: MouseEvent): [number, number] => {
    const r = wrap!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  const hitOf = ([x, y]: [number, number]) => (layout && camera ? hitAt(cb, layout, camera, x, y, scene.shown, scene.symbols, !!scene.picking) : null);
  const cursor = (c: string) => canvas && (canvas.style.cursor = c);

  function point(hit: Hit | null, [x, y]: [number, number]) {
    const same = over?.type === hit?.type && over?.i === hit?.i;
    over = hit;
    tip = hit && hit.type !== "layer" ? { hit, x, y } : null;
    if (!same) paint();
    cursor(hit && (hit.type !== "layer" || (!scene.picking && onpick)) ? "pointer" : "grab");
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button) return;
    canvas!.setPointerCapture(e.pointerId);
    pressed = at(e);
    fingers = [...fingers.filter((f) => f.id !== e.pointerId), { id: e.pointerId, at: pressed }];
    dragged = fingers.length > 1;
  }
  function onpointermove(e: PointerEvent) {
    const now = at(e);
    const finger = fingers.find((f) => f.id === e.pointerId);
    if (!finger) {
      if (e.pointerType === "mouse") point(hitOf(now), now);
      return;
    }
    const was = finger.at;
    finger.at = now;
    cancelAnimationFrame(moving);
    const other = fingers.length === 2 ? fingers.find((f) => f !== finger)?.at : undefined;
    if (other) {
      const before = Math.hypot(other[0] - was[0], other[1] - was[1]);
      const after = Math.hypot(other[0] - now[0], other[1] - now[1]);
      if (before > 0) zoom(after / before, 0, (other[0] + now[0]) / 2, (other[1] + now[1]) / 2);
      return;
    }
    // A press that slips a little is still a press.
    if (!dragged && Math.hypot(now[0] - pressed[0], now[1] - pressed[1]) < 5) return;
    dragged = true;
    tip = null;
    cursor("grabbing");
    if (camera) camera = { s: camera.s, x: camera.x - (now[0] - was[0]) / camera.s, y: camera.y - (now[1] - was[1]) / camera.s };
    paint();
  }
  /** Whether that finger was down. */
  function lift(e: PointerEvent): boolean {
    const before = fingers.length;
    fingers = fingers.filter((f) => f.id !== e.pointerId);
    return fingers.length < before;
  }
  function onpointerup(e: PointerEvent) {
    if (!lift(e)) return;
    if (!dragged && !fingers.length) {
      const hit = hitOf(at(e));
      if (hit || !scene.picking) onpick?.(hit);
    }
    cursor("grab");
  }
  function onpointerleave() {
    if (fingers.length) return;
    over = null;
    tip = null;
    paint();
  }

  // Not passive: the wheel belongs to the map, not to the page.
  $effect(() => {
    const el = wrap;
    if (!el) return;
    const onwheel = (e: WheelEvent) => {
      e.preventDefault();
      const [x, y] = at(e);
      zoom(Math.exp(-e.deltaY * (e.deltaMode ? 0.05 : e.ctrlKey ? 0.01 : 0.0022)), 0, x, y);
      tip = null;
    };
    el.addEventListener("wheel", onwheel, { passive: false });
    return () => el.removeEventListener("wheel", onwheel);
  });

  const ARROWS: Partial<Record<string, [number, number]>> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  function onkeydown(e: KeyboardEvent) {
    if (e.altKey || e.metaKey || e.ctrlKey) return;
    const d = ARROWS[e.key];
    if (d) {
      e.preventDefault();
      e.stopPropagation();
      if (camera) move({ s: camera.s, x: camera.x + (d[0] * 90) / camera.s, y: camera.y + (d[1] * 90) / camera.s }, 140);
    } else if (e.key === "+" || e.key === "=") zoom(1.35, 160);
    else if (e.key === "-") zoom(1 / 1.35, 160);
    else if (e.key === "0") whole();
  }

  /** Where a file is on the page. Browser tests press there. */
  export function spotOf(path: string): { x: number; y: number } | null {
    const r = layout?.file[cb.file(path)?.i ?? -1];
    if (!r || !camera || !wrap) return null;
    const o = wrap.getBoundingClientRect();
    return { x: o.x + (r.x + r.w / 2 - camera.x) * camera.s, y: o.y + (r.y + 15 - camera.y) * camera.s };
  }

  const tipSymbol = $derived(tip?.hit.type === "symbol" ? cb.symbols[tip.hit.i] : undefined);
  const tipFile = $derived(tip ? cb.files[tipSymbol?.file ?? tip.hit.i] : undefined);
</script>

<!-- What the map shows is on the page as text too: the Files list in Explore, and the pins in a lesson. -->
<div class="mapwrap" class:picking={scene.picking} bind:this={wrap} bind:clientWidth={w} bind:clientHeight={h}>
  <!-- svelte-ignore a11y_no_interactive_element_to_noninteractive_role -->
  <canvas
    bind:this={canvas}
    style:width="{w}px"
    style:height="{h}px"
    tabindex="0"
    role="img"
    aria-label={label ?? `Map of ${cb.name}. The Files list holds the same files as text.`}
    {onpointerdown}
    {onpointermove}
    {onpointerup}
    onpointercancel={lift}
    {onpointerleave}
    {onkeydown}
    ondblclick={(e) => zoom(1.8, 220, ...at(e))}
  ></canvas>
  <div class="pins" bind:this={labels}>
    {#each pins as p (`${p.n}-${p.file}`)}
      <button type="button" class="mpin" data-f={p.file} data-k={fileKey(p.file)} onclick={() => onpick?.({ type: "file", i: p.file }, p.n)}
        ><b>{p.n}</b><span>{p.label ?? cb.files[p.file]?.tile}</span></button
      >
    {/each}
  </div>
  {#if tip && tipFile}
    <div class="tip" style:left="{Math.min(w - 250, Math.max(8, tip.x + 14))}px" style:top="{tip.y > h - 130 ? tip.y - 108 : tip.y + 18}px">
      {#if scene.picking}
        <strong><FileName f={tipFile} /></strong>
        <p>{cb.layers[tipFile.layer]?.title}</p>
      {:else if tipSymbol}
        <strong class="mono">{tipSymbol.full}</strong>
        <p>{kindName(tipSymbol.kind)} in {tipFile.name}, lines {tipSymbol.start} to {tipSymbol.end}</p>
        {#if tipSymbol.summary}<p class="clamp">{tipSymbol.summary}</p>{/if}
      {:else}
        <strong><FileName f={tipFile} /></strong>
        <p>
          <Cat category={tipFile.category} />
          {plural(tipFile.lines, "line")}{tipFile.level >= 0 ? `, ${levelName(tipFile.level).toLowerCase()}` : ""}
        </p>
        {#if scene.colour === "age"}
          <p>Changed: {ageName(ageOf(tipFile)).toLowerCase()}</p>
        {:else if tipFile.summary}<p class="clamp">{tipFile.summary}</p>{/if}
      {/if}
    </div>
  {/if}
  <div class="zoom">
    {@render corner?.()}
    <button type="button" aria-label="Zoom in" onclick={() => zoom(1.5, 200)}><Icon n="plus" /></button>
    <button type="button" aria-label="Zoom out" onclick={() => zoom(1 / 1.5, 200)}><Icon n="minus" /></button>
    <button type="button" aria-label="Show the whole map" title="Show the whole map" onclick={whole}><Icon n="fit" /></button>
  </div>
</div>
