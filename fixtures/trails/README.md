# Trail fixtures

Trail files (`.cairn/trail/*.json`, see `docs/design/learn.md`) written for the
tests of `cairn_paths::trail::files` and of `cairn trail check`, over
`fixtures/repos/rust-notes`. They live here and not in the fixture repository,
so that no other test that serves `rust-notes` sees a written trail: a test
copies the repository to a temporary directory and adds the file it needs.

| File | What is in it |
| --- | --- |
| `rust-notes.json` | every key a trail file can have, every kind of question, and nothing wrong |
| `moved-on.json` | a lesson for code that has moved on: a symbol, the line of a question and a stop that are gone |
| `marks.json` | no trail file: texts, and the numbers of places in each, for `cairn_core::trail::Pins` and for `ui/src/lib/atlas/text.ts` |

What is wrong with a file or the folder as a whole (a link, a size, a number of
files, text that is not JSON) is built by the tests.
