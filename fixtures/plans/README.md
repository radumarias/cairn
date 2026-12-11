# Plan fixtures

Onboarding plans (`.cairn/plans/<name>.toml`, see `docs/design/teams.md`,
section 1) written for the tests of `cairn_paths::plans`, over
`fixtures/repos/rust-notes`. They live here and not in the fixture repository,
so that no other test that serves `rust-notes` sees a plan: a test copies the
repository to a temporary directory and adds the plan it needs.

| File | Row of the design note's problem table |
| --- | --- |
| `onboarding.toml` | none: the note's example plan, which composes with no problem; copied under a bad name, it is the file-name row |
| `not-toml.toml`, `unknown-key.toml`, `repeated-id.toml`, `malformed-id.toml`, `too-many-steps.toml`, `note-too-long.toml` | not valid TOML, an unknown key, a repeated or malformed `id`, a broken limit |
| `newer-format.toml` | `format` newer than this build reads |
| `include-missing.toml` | an `include` that names no generated path |
| `file-missing.toml` | a `file` named by no node of the graph |
| `symbol-missing.toml` | a `symbol` not in the file, or ambiguous |

The rows about the directory (more than 64 plan files, more than 1,000 entries,
a symbolic link) and a file over 256 KiB are built by the tests, from these
files, in a temporary directory.
