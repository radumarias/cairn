// The Sigma.js renderer. Camera thresholds turn zooming into opening and
// closing frames; transitions fly into the opened item and out of the closed one.
import { createEdgeCurveProgram } from "@sigma/edge-curve";
import Graph from "graphology";
import Sigma from "sigma";
import {
  DEFAULT_EDGE_ARROW_HEAD_PROGRAM_OPTIONS,
  EdgeArrowProgram,
  EdgeLineProgram,
  drawDiscNodeLabel,
  type NodeHoverDrawingFunction,
} from "sigma/rendering";
import type { MapRenderer, RendererEvents, Transition } from "./renderer";
import { withOpacity, type StyledEdge, type StyledFrame, type StyledNode } from "./style";

/** Zoomed in past this camera ratio, the item nearest the centre opens. */
export const OPEN_RATIO = 0.4;
/** Zoomed out past this camera ratio, the frame closes. */
export const CLOSE_RATIO = 2.5;
const DURATION = 280;
/** Gentler than the library's 0.25: cheaper to draw and less tangled. */
const CURVATURE = 0.15;
/** After a zoom opened or closed a frame, further zooming is ignored this long. */
const COOLDOWN = 800;

function nodeAttributes(n: StyledNode) {
  return {
    x: n.x,
    y: n.y,
    size: n.size,
    color: withOpacity(n.color, n.opacity),
    label: n.label,
    hidden: n.hidden,
    forceLabel: n.forceLabel,
    highlighted: n.highlighted,
    openable: n.openable,
  };
}

function edgeAttributes(e: StyledEdge) {
  const type = e.shape === "curved" ? (e.arrow ? "curvedArrow" : "curved") : e.arrow ? "arrow" : "line";
  return { size: e.size, color: withOpacity(e.color, e.opacity), hidden: e.hidden, type };
}

/** The hovered or highlighted label on a pill in the theme's colours (Sigma's own is white). */
function hoverPill(fill: string, stroke: string): NodeHoverDrawingFunction {
  return (ctx, data, settings) => {
    if (typeof data.label === "string") {
      const size = settings.labelSize;
      ctx.font = `${settings.labelWeight} ${size}px ${settings.labelFont}`;
      const h = Math.max(data.size * 2, size) + 8;
      const w = data.size * 2 + 3 + ctx.measureText(data.label).width + 12;
      ctx.beginPath();
      const [x, y] = [data.x - data.size - 4, data.y - h / 2];
      // `roundRect` is missing in older browsers: a plain box there.
      if (typeof ctx.roundRect === "function") ctx.roundRect(x, y, w, h, h / 2);
      else ctx.rect(x, y, w, h);
      ctx.fillStyle = fill;
      ctx.fill();
      ctx.strokeStyle = stroke;
      ctx.lineWidth = 1;
      ctx.stroke();
    }
    drawDiscNodeLabel(ctx, data, settings);
  };
}

export function createSigmaRenderer(container: HTMLElement, events: RendererEvents): MapRenderer {
  const css = getComputedStyle(container);
  const text = css.getPropertyValue("--text").trim() || "#1c1917";
  const font = css.getPropertyValue("--font").trim() || "system-ui, sans-serif";
  const pill = hoverPill(css.getPropertyValue("--surface-2").trim() || "#ffffff", css.getPropertyValue("--border-strong").trim() || "#d6d3d1");
  const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const duration = reduced ? 0 : DURATION;

  const graph = new Graph({ type: "directed", multi: false });
  const sigma = new Sigma(graph, container, {
    defaultEdgeType: "arrow",
    edgeProgramClasses: {
      arrow: EdgeArrowProgram,
      line: EdgeLineProgram,
      curved: createEdgeCurveProgram({ defaultCurvature: CURVATURE }),
      curvedArrow: createEdgeCurveProgram({ defaultCurvature: CURVATURE, arrowHead: DEFAULT_EDGE_ARROW_HEAD_PROGRAM_OPTIONS }),
    },
    enableEdgeEvents: true,
    hideEdgesOnMove: false,
    hideLabelsOnMove: false,
    renderEdgeLabels: false,
    labelColor: { color: text },
    labelFont: font,
    defaultDrawNodeHover: pill,
    labelRenderedSizeThreshold: 4,
    minCameraRatio: 0.1,
    maxCameraRatio: 5,
    stagePadding: 48,
    zIndex: true,
  });
  const camera = sigma.getCamera();

  // `running` counts transitions in flight: zoom thresholds are off meanwhile.
  // `generation` lets a newer `show` cut an older one short. `cooldown` keeps
  // one long zoom from firing twice.
  let running = 0;
  let generation = 0;
  let cooldown = 0;
  let canGoUp = false;
  let dead = false;
  /** The newest style for the frame being shown, so a restyle during a transition is not lost. */
  let current: StyledFrame | null = null;

  // Nothing reaches the view once it is gone, even from an animation in flight.
  const emit: RendererEvents = {
    select: (k) => !dead && events.select(k),
    open: (k) => !dead && events.open(k),
    up: () => !dead && events.up(),
    hoverNode: (k, at) => !dead && events.hoverNode(k, at),
    hoverEdge: (k, at) => !dead && events.hoverEdge(k, at),
  };

  sigma.on("clickNode", ({ node }) => emit.select(node));
  sigma.on("clickStage", () => emit.select(null));
  sigma.on("doubleClickNode", (e) => {
    e.preventSigmaDefault();
    if (graph.getNodeAttribute(e.node, "openable")) emit.open(e.node);
  });
  sigma.on("enterNode", ({ node, event }) => emit.hoverNode(node, { x: event.x, y: event.y }));
  sigma.on("leaveNode", () => emit.hoverNode(null, null));
  sigma.on("enterEdge", ({ edge, event }) => emit.hoverEdge(edge, { x: event.x, y: event.y }));
  sigma.on("leaveEdge", () => emit.hoverEdge(null, null));

  // Semantic zoom: past a threshold, zooming becomes opening or closing a frame.
  // Sigma zooms towards the pointer, so the item to open is the one nearest the
  // pointer of the last wheel turn; with no pointer (keys, buttons), the centre.
  let pointer: { x: number; y: number } | null = null;
  const at = (clientX: number, clientY: number) => {
    const r = container.getBoundingClientRect();
    pointer = { x: clientX - r.left, y: clientY - r.top };
  };
  const onWheel = (e: WheelEvent) => {
    // No wheel zoom while frames change; Sigma's own zoom setting would also
    // freeze the transition's camera.
    if (running > 0) {
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    at(e.clientX, e.clientY);
  };
  const onTouch = (e: TouchEvent) => {
    const [a, b] = [e.touches[0], e.touches[1]];
    if (a && b) at((a.clientX + b.clientX) / 2, (a.clientY + b.clientY) / 2);
  };
  container.addEventListener("wheel", onWheel, { passive: false, capture: true });
  container.addEventListener("touchmove", onTouch, { passive: true, capture: true });
  // Sigma follows the window's size only; a resized panel beside the map changes the container's.
  const resized = typeof ResizeObserver === "function" ? new ResizeObserver(() => sigma.scheduleRefresh()) : null;
  resized?.observe(container);
  sigma.on("doubleClickStage", ({ event }) => (pointer = { x: event.x, y: event.y }));

  // When a zoom asked for a frame change that did not come (the item failed to
  // load, the view ignored it), the camera goes back to normal instead of
  // asking again and again.
  let retreat: ReturnType<typeof setTimeout> | undefined;
  const expectShow = () => {
    const gen = generation;
    clearTimeout(retreat);
    retreat = setTimeout(() => {
      if (!dead && gen === generation && running === 0) void camera.animate({ ratio: 1 }, { duration });
    }, COOLDOWN);
  };

  const onCamera = (state: { x: number; y: number; ratio: number }) => {
    if (dead || running > 0 || performance.now() < cooldown) return;
    if (state.ratio < OPEN_RATIO) {
      const key = nearestOpenable();
      if (key) {
        cooldown = performance.now() + COOLDOWN;
        expectShow();
        emit.open(key);
      }
    } else if (state.ratio > CLOSE_RATIO && canGoUp) {
      cooldown = performance.now() + COOLDOWN;
      expectShow();
      emit.up();
    }
  };
  camera.on("updated", onCamera);

  /** The openable item on screen nearest the pointer (or the centre), if any. */
  function nearestOpenable(): string | null {
    const { width, height } = sigma.getDimensions();
    const { x: cx, y: cy } = pointer ?? { x: width / 2, y: height / 2 };
    let best: string | null = null;
    let bestD = Infinity;
    graph.forEachNode((key, attrs) => {
      if (!attrs.openable || attrs.hidden) return;
      const d = sigma.getNodeDisplayData(key);
      if (!d) return;
      const p = sigma.framedGraphToViewport({ x: d.x, y: d.y });
      if (p.x < 0 || p.y < 0 || p.x > width || p.y > height) return;
      const dist = (p.x - cx) ** 2 + (p.y - cy) ** 2;
      if (dist < bestD) [best, bestD] = [key, dist];
    });
    return best;
  }

  async function animate(state: { x?: number; y?: number; ratio: number }, easing: "quadraticIn" | "quadraticOut") {
    if (duration === 0) camera.setState(state);
    else await camera.animate(state, { duration, easing });
  }

  function load({ nodes, edges }: StyledFrame) {
    graph.clear();
    for (const [key, n] of nodes) graph.addNode(key, nodeAttributes(n));
    for (const [key, e] of edges) graph.addDirectedEdgeWithKey(key, e.source, e.target, edgeAttributes(e));
    sigma.refresh();
  }

  return {
    async show(frame, transition: Transition, focus, up) {
      const gen = ++generation;
      const live = () => gen === generation;
      current = frame;
      running++;
      canGoUp = up;
      try {
        // Stop a zoom still in flight, or it would keep moving the camera over the new frame.
        if (camera.isAnimated()) await camera.animate(camera.getState(), { duration: 1 });
        if (transition === "in" && focus && graph.hasNode(focus)) {
          const d = sigma.getNodeDisplayData(focus);
          if (d) await animate({ x: d.x, y: d.y, ratio: 0.15 }, "quadraticIn");
        } else if (transition === "out") {
          await animate({ ratio: 4 }, "quadraticIn");
        }
        // A newer frame arrived meanwhile: it draws itself.
        if (!live()) return;
        // Sigma does not report leaving a node it clears.
        emit.hoverNode(null, null);
        emit.hoverEdge(null, null);
        load(current ?? frame);
        if (transition === "in") {
          camera.setState({ x: 0.5, y: 0.5, ratio: 3, angle: 0 });
          await animate({ x: 0.5, y: 0.5, ratio: 1 }, "quadraticOut");
        } else if (transition === "out" && focus && graph.hasNode(focus)) {
          const d = sigma.getNodeDisplayData(focus);
          if (d) camera.setState({ x: d.x, y: d.y, ratio: 0.15, angle: 0 });
          await animate({ x: 0.5, y: 0.5, ratio: 1 }, "quadraticOut");
        } else {
          camera.setState({ x: 0.5, y: 0.5, ratio: 1, angle: 0 });
        }
      } finally {
        running--;
      }
    },
    restyle(frame) {
      current = frame;
      for (const [key, n] of frame.nodes) if (graph.hasNode(key)) graph.mergeNodeAttributes(key, nodeAttributes(n));
      for (const [key, e] of frame.edges) if (graph.hasEdge(key)) graph.mergeEdgeAttributes(key, edgeAttributes(e));
    },
    reveal(key) {
      const d = graph.hasNode(key) ? sigma.getNodeDisplayData(key) : undefined;
      if (!d || running > 0) return;
      const p = sigma.framedGraphToViewport({ x: d.x, y: d.y });
      const { width, height } = sigma.getDimensions();
      const margin = 40;
      if (p.x < margin || p.y < margin || p.x > width - margin || p.y > height - margin) {
        void camera.animate({ x: d.x, y: d.y }, { duration });
      }
    },
    destroy() {
      dead = true;
      camera.removeListener("updated", onCamera);
      clearTimeout(retreat);
      container.removeEventListener("wheel", onWheel, { capture: true });
      container.removeEventListener("touchmove", onTouch, { capture: true });
      resized?.disconnect();
      sigma.kill();
    },
  };
}
