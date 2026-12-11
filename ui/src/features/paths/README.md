# Paths: list and full-screen player

- `#/paths` lists the paths with time estimates and how many steps were read.
- `#/paths?id=<path id>&step=<0-based index>` is the player: steps on the left,
  lesson and code in the middle, position and graph facts on the right. Build
  links with `pathHref(id, step?)` from `url.ts`. Without `step` the player
  resumes at the first step with no `read`/`passed`/`failed` record. The URL is
  rewritten (no history entry) as the learner moves.
- Showing a step POSTs `/api/progress` (not again for a passed or failed step).

## Keys

`n`, `j`, Right arrow: next step. `p`, `k`, Left arrow: previous. `1` to `9`:
pick (or toggle, for several answers) a checkpoint choice. `Enter`: check the
answer. `r`: try again after a wrong answer.

## Lesson slot

`LessonSlot.svelte` (props `{pathId, step, nodes?}`) shows the narration of the
step's own slot (`step.slot`: often the node or area it is about, so two steps
share one narration) through `NarrationSlot`, written on open by the local agent,
each sentence with its `file:line` citation. With no agent, or no sentence that
cited the code, it shows each focus node's signature and doc comment (or graph
summary).

## Paths the server cannot build (change-prep reading list)

`GET /api/path?id=task:<node id>` returns 404: the server only knows the paths
it generates. To open a reading list from change prep, store it before linking
to `pathHref("task:<node id>")`, either

- `sessionStorage["cairn.path.<id>"] = JSON.stringify(path)`, or
- `history.pushState({ cairnPath: path }, "", pathHref(id))`.

`path` is a `Path` (the `reading` of `getChangePrep`) or a `PathView`
(`{path, nodes}`). Given a bare `Path`, the player reads each focus node with
`GET /api/node`. For `task:` ids the handed path is used first; for any other
id it is used only when the server fails.

## Plans

A path of kind `plan` (`plan:<name>`, committed by a lead) is listed first under "From your team". A step's `note` is shown as text, never as HTML. A step with no `source` and no focus nodes shows its note alone: no code, no narration, no number in the step list. `Path.problems` show on the plan's row (those with `step: null`, and a count) and as notices in the player.
