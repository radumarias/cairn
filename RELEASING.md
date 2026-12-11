# Releasing Cairn

Releases are built by `dist` 0.34.0 from `dist-workspace.toml` and
`.github/workflows/release.yml`. Design: `docs/design/packaging.md`, section 1.

## Before the first tag

The first tag waits for #155 and #156 (the graphify install hint and
`cairn doctor`). The installer's closing message names `cairn doctor` and the
install line `uv tool install "graphifyy>=0.9.128,<0.10"`, and both are only
right once those are merged.

The owner also needs to:

- decide whether the first tag is v0.1.0 as soon as that is merged, or after the
  M3 gate (design note, open question 5);
- check the GitHub Release and the shell installer once on the first tag (see
  "Checked only on the first tag" below);
- create `radumarias/homebrew-tap` and the `HOMEBREW_TAP_TOKEN` secret only when
  the Homebrew task (P5) starts. The installer list here is `shell` only.

## Cutting a release

1. Make sure `main` is green and `[workspace.package] version` in `Cargo.toml` is
   the version to release.
2. `pr-run-mode` in `dist-workspace.toml` must be `"plan"` (see below). `dist` with `"plan"` omits the Rust cache step from `release.yml`; regenerate in that mode.
3. Tag `main` and push the tag: `git tag v<version> && git push origin v<version>`.
4. The `Release` workflow builds the four archives (Linux x64 and arm64 static
   musl, macOS arm64 and Intel) with the UI embedded, then the `Smoke` workflow
   unpacks each one on its own kind of runner. Only if every smoke job succeeds
   does `host` create the GitHub Release (archives, checksums, shell installer,
   attestations).
5. Check one archive: `gh attestation verify <archive> --repo radumarias/cairn`.

## Dry run on a pull request

`pr-run-mode = "upload"` makes every pull request build and upload all archives
and run the smoke job, without publishing. It builds all four targets on every
pull request, so keep it `"upload"` only on a release-preparation pull request,
and set it back to `"plan"` before merging. No tag is needed.

## The UI guard

The build-setup file `.github/build-setup.yml` builds `ui/` and writes
`CAIRN_REQUIRE_UI=1` to `$GITHUB_ENV`. With that variable set,
`crates/cairn-server/build.rs` fails the build if `ui/dist/index.html` is
missing, so a release never ships the placeholder page. The variable is tracked
with `rerun-if-env-changed`.

## Hand edits to release.yml

`dist` 0.34.0 cannot make publishing wait for a `host-jobs` smoke job: it runs the
job in parallel with `host`, which creates the public release, and it generates
`uses: $/.github/workflows/smoke.yml`, which GitHub rejects. The owner decided to
keep `dist`'s workflow and edit it by hand, with `allow-dirty = ["ci"]` in
`dist-workspace.toml` so that `dist` accepts the edited file. While that setting
is on, `dist generate` refuses to run and `dist plan` does not check
`release.yml`.

Every hand edit is marked `HAND EDIT n of 2` in `release.yml`:

1. **`host` waits for smoke.** In the `host` job, add `custom-smoke` to `needs:` and
   append `&& needs.custom-smoke.result == 'success'` to its `if:`. `host`
   creates the release (`gh release create`), so a failed or skipped smoke job
   now stops publishing. `announce` needs `host` to succeed, so it waits too.
2. **Fix the smoke job's `uses:`.** In the `custom-smoke` job, replace
   `uses: $/.github/workflows/smoke.yml` with
   `uses: ./.github/workflows/smoke.yml`.

To upgrade `dist` or change its config:

1. Comment out `allow-dirty` in `dist-workspace.toml`, run `dist generate`
   (`--mode=ci`), and put `allow-dirty = ["ci"]` back.
2. Re-apply the two edits above and look at the diff for anything else `dist`
   changed.
3. Run `python3 .github/scripts/check-release-gate.py`.

The check also runs in CI (`.github/workflows/release-gate.yml`) on every change
to `release.yml`, `smoke.yml` or `dist-workspace.toml`. It fails if `host` or any
job that creates the release does not list `custom-smoke` in `needs:` or does not
require its `success`, or if the `uses:` path is wrong.

## Other things to know

- A new target in `dist-workspace.toml` must also be added to the matrix in `.github/workflows/smoke.yml`; nothing cross-checks them.
- Only `cairn-cli` is released. `cairn-agent` ships a test helper, `fake-agent`,
  so its `Cargo.toml` has `[package.metadata.dist] dist = false`.
- Archives and the installer take the package name: `cairn-cli-<target>.tar.xz`
  and `cairn-cli-installer.sh`. The binary inside is `cairn`.
- `install-success-msg` is pasted by `dist` into a double-quoted shell string, so
  the quotes around `graphifyy>=0.9.128,<0.10` are escaped in
  `dist-workspace.toml`. Unescaped, the installer would redirect output to files.
  Check the text with `dist build --artifacts=global` and read
  `target/distrib/cairn-cli-installer.sh`.
- `dist` drops `working-directory` from build-setup steps, so
  `.github/build-setup.yml` uses `cd ui`.

## Smoke test

`.github/workflows/smoke.yml` runs `.github/smoke.sh` on each archive: `--version`
prints the tag's version; without graphify `cairn serve` exits 3 with the install
hint; with graphify 0.9.128 `cairn build fixtures/repos/rust-notes` succeeds and
the tokened URL printed by `cairn serve` returns the real UI, not the placeholder.

## Checked only on the first tag

These cannot be checked without a tag: that `host` really skips the release when a
smoke job fails; the GitHub Release, its checksums and the shell installer's
download URLs; and the installer's closing message on a real machine. The
archives, attestations and smoke job can be checked earlier with a dry run.
