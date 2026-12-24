/** The drawings of the icons, on a grid of 16, and of the small pictures beside the starting questions, on one of 28. */
export const ICONS = {
  search: "M7 12.5a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11ZM11 11l3.5 3.5",
  sun: "M8 11a3 3 0 1 0 0-6 3 3 0 0 0 0 6ZM8 1v1.6M8 13.4V15M1 8h1.6M13.4 8H15M3 3l1.2 1.2M11.8 11.8 13 13M3 13l1.2-1.2M11.8 4.2 13 3",
  moon: "M13.5 9.6A6 6 0 0 1 6.4 2.5a6 6 0 1 0 7.1 7.1Z",
  auto: "M2 3h12v8H2zM6 14h4M8 11v3",
  filter: "M2 3.5h12M4.2 8h7.6M6.4 12.5h3.2",
  close: "m4 4 8 8M12 4l-8 8",
  check: "m3 8.5 3.2 3.2L13 5",
  left: "M10 3 5 8l5 5",
  right: "m6 3 5 5-5 5",
  down: "m3 6 5 5 5-5",
  plus: "M8 3v10M3 8h10",
  minus: "M3 8h10",
  fit: "M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4",
  eye: "M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8ZM8 10a2 2 0 1 0 0-4 2 2 0 0 0 0 4Z",
  eyeoff: "M2 2l12 12M6 4a6 6 0 0 1 2-.5C12 3.5 14.5 8 14.5 8a11 11 0 0 1-2 2.5M10 12a6 6 0 0 1-2 .5C4 12.5 1.5 8 1.5 8A11 11 0 0 1 4 5.2",
  code: "m5.5 4-4 4 4 4M10.5 4l4 4-4 4",
  map: "M1.5 3.5 6 2l4 1.5L14.5 2v10.5L10 14l-4-1.5L1.5 14zM6 2v10.5M10 3.5V14",
  diagram: "M5.5 1.5h5v4h-5zM1.5 10.5h5v4h-5zM9.5 10.5h5v4h-5zM8 5.5V8M4 10.5V8h8v2.5",
  help: "M6 6a2 2 0 1 1 2.9 1.8c-.6.3-.9.7-.9 1.4M8 11.7v.1M8 14.5a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13Z",
  route: "M3.5 13.5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6ZM12.5 6.1a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6ZM5.3 11.7H10.5a2 2 0 0 0 2-2V6.1",
  play: "M5 3.5v9l7.5-4.5z",
  pause: "M5.5 3.5v9M10.5 3.5v9",
  sheet: "M3.5 1.5h6l3 3v10h-9zM9.5 1.5v3h3M5.5 8h5M5.5 11h5",
  swap: "M4 3 1.5 5.5 4 8M1.5 5.5h11M12 8l2.5 2.5L12 13M14.5 10.5h-11",
  warn: "M8 2 1.5 13.5h13zM8 6.5v3.5M8 12v.1",
  send: "M2 8h11M9 4l4 4-4 4",
  again: "M13 8a5 5 0 1 1-1.5-3.6M13 2v3h-3",
  list: "M5.5 4H14M5.5 8H14M5.5 12H14M2 4h.1M2 8h.1M2 12h.1",
  info: "M8 7.5V11.5M8 5v.1M8 14.5a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13Z",
  target: "M8 14a6 6 0 1 0 0-12 6 6 0 0 0 0 12ZM8 9.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3Z",
} as const;
export type IconName = keyof typeof ICONS;

const GLYPHS = {
  layers: "M4 5h20v5H4zM4 12h9v5H4zM15 12h9v5h-9zM4 19h20v4H4z",
  seq: "M6 4v20M14 4v20M22 4v20M6 9h8M14 14h8M14 20H6M12 7.4 14 9l-2 1.6M20 12.4l2 1.6-2 1.6M8 18.4 6 20l2 1.6",
  forms: "M9 4h12v15H9zM6.5 7v14.5H18M12 8.5h6M12 11.5h6M12 14.5h3.5",
  check: "M5 6h18M5 11h11M5 16h7M14 19.5l3 3 6.5-7.5",
  rings: "M14 14m-2 0a2 2 0 1 0 4 0a2 2 0 1 0-4 0M14 14m-6 0a6 6 0 1 0 12 0a6 6 0 1 0-12 0M14 14m-10 0a10 10 0 1 0 20 0a10 10 0 1 0-20 0",
  bars: "M4 4v20M4 7h7M11 12.5h9M20 18h4",
  tree: "M6 4v17h5M6 9h5M6 15h5M13 7h10v4H13zM13 13h7v4h-7zM13 19h10v4H13z",
  map: "M4 5h9v7H4zM15 5h9v4h-9zM15 11h9v12h-9zM4 14h9v9H4zM17.5 14.5h4M6.5 8.5h4",
  ring: "M11.5 3h5v4h-5zM21 11.5h4v4h-4zM17 21h5v4h-5zM6 21h5v4H6zM3 11.5h4v4H3zM16.5 6.5l5 5M11.5 6.5 6 11.5M7 14.5l11 6.5M20.5 21l1.5-5.5",
} as const;
/** The picture with this name, else the map. The names come from trail files. */
export const glyph = (name: string): string => (Object.hasOwn(GLYPHS, name) ? GLYPHS[name as keyof typeof GLYPHS] : GLYPHS.map);
