// The Sigma.js renderer. Camera thresholds turn zooming into opening and
// closing frames; transitions fly into the opened item and out of the closed one.
import { createEdgeCurveProgram } from "@sigma/edge-curve";
import Graph from "graphology";
import Sigma from "sigma";
import { DEFAULT_EDGE_ARROW_HEAD_PROGRAM_OPTIONS, EdgeArrowProgram, EdgeLineProgram } from "sigma/rendering";
import type { MapRenderer, RendererEvents, Transition } from "./renderer";
import { withOpacity, type StyledEdge, type StyledNode } from "./style";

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

export function createSigmaRenderer(container: HTMLElement, events: RendererEvents): MapRenderer {
  const css = getComputedStyle(container);
  const text = css.getPropertyValue("--text").trim() || "#1c1917";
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

  sigma.on("clickNode", ({ node }) => events.select(node));
  sigma.on("clickStage", () => events.select(null));
  sigma.on("doubleClickNode", (e) => {
    e.preventSigmaDefault();
    if (graph.getNodeAttribute(e.node, "openable")) events.open(e.node);
  });
  sigma.on("enterNode", ({ node, event }) => events.hoverNode(node, { x: event.x, y: event.y }));
  sigma.on("leaveNode", () => events.hoverNode(null, null));
  sigma.on("enterEdge", ({ edge, event }) => events.hoverEdge(edge, { x: event.x, y: event.y }));
  sigma.on("leaveEdge", () => events.hoverEdge(null, null));

  // Semantic zoom: past a threshold, zooming becomes opening or closing a frame.
  camera.on("updated", (state) => {
    if (running > 0 || performance.now() < cooldown) return;
    if (state.ratio < OPEN_RATIO) {
      const key = nearestOpenable(state.x, state.y);
      if (key) {
        cooldown = performance.now() + COOLDOWN;
        events.open(key);
      }
    } else if (state.ratio > CLOSE_RATIO && canGoUp) {
      cooldown = performance.now() + COOLDOWN;
      events.up();
    }
  });

  function nearestOpenable(cx: number, cy: number): string | null {
    let best: string | null = null;
    let bestD = Infinity;
    graph.forEachNode((key, attrs) => {
      if (!attrs.openable) return;
      const d = sigma.getNodeDisplayData(key);
      if (!d) return;
      const dist = (d.x - cx) ** 2 + (d.y - cy) ** 2;
      if (dist < bestD) [best, bestD] = [key, dist];
    });
    return best;
  }

  async function animate(state: { x?: number; y?: number; ratio: number }, easing: "quadraticIn" | "quadraticOut") {
    if (duration === 0) camera.setState(state);
    else await camera.animate(state, { duration, easing });
  }

  function load(nodes: Map<string, StyledNode>, edges: Map<string, StyledEdge>) {
    graph.clear();
    for (const [key, n] of nodes) graph.addNode(key, nodeAttributes(n));
    for (const [key, e] of edges) graph.addDirectedEdgeWithKey(key, e.source, e.target, edgeAttributes(e));
    sigma.refresh();
  }

  return {
    async show(frame, transition: Transition, focus, up) {
      const gen = ++generation;
      const live = () => gen === generation;
      running++;
      canGoUp = up;
      try {
        if (transition === "in" && focus && graph.hasNode(focus)) {
          const d = sigma.getNodeDisplayData(focus);
          if (d) await animate({ x: d.x, y: d.y, ratio: 0.15 }, "quadraticIn");
        } else if (transition === "out") {
          await animate({ ratio: 4 }, "quadraticIn");
        }
        // A newer frame arrived meanwhile: it draws itself.
        if (!live()) return;
        load(frame.nodes, frame.edges);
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
      sigma.kill();
    },
  };
}
