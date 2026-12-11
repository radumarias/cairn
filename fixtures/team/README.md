# Progress exports for tests

Files a lead might save under `.cairn/team/`. `not-an-export.json`,
`future-version.json`, `unknown-state.json` and `missing-hash.json` are the
ways a file fails to be an export. Exports that name real steps are written by
the tests from the paths the server gives, since step ids and hashes belong to
the fixture repository.
