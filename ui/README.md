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
- Feature tasks own `src/features/<name>/` and replace `Route.svelte` there; `src/lib/registry.ts`
  maps route ids to those components.
- Styling uses the tokens in `src/app.css` (light and dark). Fonts are system fonts; load nothing from a third party.
