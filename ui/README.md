# Cairn UI

Svelte 5 + TypeScript single-page app. Built to `ui/dist/` for `rust-embed`.

| Command | What |
| --- | --- |
| `npm run dev -- --mock` | dev server; `/api/*` is answered from `fixtures/api/` |
| `npm run gen:api` | regenerate `src/api/schema.d.ts` from `api/openapi.yaml` (commit the result) |
| `npm run check` / `lint` / `test` / `build` | the CI checks; `build` also fails on any external URL in `dist/` |
| `npm run test:e2e` | Playwright against the mock dev server; set `CAIRN_CHROMIUM` to use an installed browser |

- Routes live in the URL fragment (`/{token}/#/map`); API calls are relative (`api/repo`).
  Use `get()` from `src/api/client.ts`, which is typed from the contract.
- Mock mode: `?mock=<variant>` on the page (or on a request) picks `<operationId>.<variant>.json`;
  `?mock=error.<code>` returns that error with its status. `POST` operations resolve by method.
- One route renders the workspace shell (`src/app/`): toolbar, breadcrumb, the canvas in the
  middle and the side panel (Info, Files, Tour). The fragment picks the canvas view (`#/map`,
  `#/trace?from=&to=`) and the selection (`#/node?id=<id>` or `#/node/<id>`).
- Shared state lives in `src/lib/workspace/`: a pure reducer (`model.ts`) behind the `Workspace`
  store (`useWorkspace()` in components). A canvas view is a `CanvasView` (`canvas.ts`) listed in
  `src/app/views.ts`; it gets `{ workspace }` as props. The first entry is the default: the
  card canvas (`src/features/canvas/`, `#/explore`); the Sigma map stays as "Overview graph".
- Feature tasks own `src/features/<name>/` and replace `Route.svelte` there; `src/lib/registry.ts`
  maps route ids to those components.
- Styling uses the design tokens in `src/lib/theme/tokens.css` (dark by default, light by
  `data-theme="light"`); base element styles are in `src/app/app.css`. Use the tokens, never raw
  colours. Fonts are system fonts; load nothing from a third party.
