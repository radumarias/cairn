export interface Route {
  id: string;
  label: string;
  /** Fragment path, as in `/{token}/#/map`. */
  path: string;
}

export const routes: Route[] = [
  { id: "start", label: "Start here", path: "/start" },
  { id: "map", label: "Map", path: "/map" },
  { id: "paths", label: "Paths", path: "/paths" },
  { id: "trace", label: "Trace", path: "/trace" },
  { id: "ask", label: "Ask", path: "/ask" },
  { id: "change", label: "Change prep", path: "/change" },
  { id: "progress", label: "Progress", path: "/progress" },
  { id: "settings", label: "Settings", path: "/settings" },
];

/** Routes reached by link, not shown in the navigation. */
export const hiddenRoutes: Route[] = [{ id: "node", label: "Node", path: "/node" }];

/** The route a fragment such as `#/map?x=1` names; unknown fragments fall back to Start here. */
export function routeFor(hash: string): Route {
  const path = hash.replace(/^#/, "").split("?")[0] ?? "";
  return [...routes, ...hiddenRoutes].find((r) => r.path === path) ?? routes[0]!;
}
