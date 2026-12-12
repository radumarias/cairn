# Install Cairn

Cairn runs on Linux and macOS. Windows x64 is coming as a preview; there is no
Windows install yet. There is no desktop app: `cairn serve` opens Cairn in your
browser.

Cairn needs the local graphify CLI, which you install once with uv. It never
installs graphify for you and never calls hosted Graphify. No API key or account
is needed.

## 1. Install cairn

Pick one.

### Shell installer (Linux and macOS)

This applies from the first release; no release is tagged yet, so until then
build from source (below).

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/radumarias/cairn/releases/latest/download/cairn-cli-installer.sh | sh
```

It downloads the archive for your machine (`cairn-cli-<target>.tar.xz`: Linux x64
and arm64, static; macOS arm64 and Intel) and puts the `cairn` binary in the
directory the installer prints, usually `~/.cargo/bin` or `~/.local/bin`. Make
sure that directory is on your `PATH`. Its closing message repeats step 2 below.

### Homebrew

Not available yet: the Homebrew tap does not exist. This page will say so when
it does.

### Build from source

You need Rust stable (1.88 or newer; `rustup` reads `rust-toolchain.toml`) and
Node.js 22.

```bash
git clone https://github.com/radumarias/cairn.git
cd cairn
(cd ui && npm ci && npm run build)    # the UI is embedded at compile time
cargo install --locked --path crates/cairn-cli
```

Build the UI first. If you build it later, run
`touch crates/cairn-server/build.rs` and build the binary again, or it serves a
page that says the UI is not built.

## 2. Install graphify

Three steps. The PyPI package is `graphifyy` (double y); the command it installs
is `graphify`. The single-y package is a different project.

1. Install [uv](https://docs.astral.sh/uv/) if you do not have it. graphify needs
   Python 3.11.5 to 3.14; uv can fetch one.
2. Install graphify in the range Cairn supports (0.9.128 or newer in the 0.9
   line):

   ```bash
   uv tool install "graphifyy>=0.9.128,<0.10"
   ```

3. Check it: `cairn doctor` (next section).

If graphify is installed but not on `PATH`, run `uv tool update-shell` and open a
new terminal. Or point Cairn at the executable (not its directory) with
`CAIRN_GRAPHIFY_BIN=/path/to/graphify`.

## 3. Check with `cairn doctor`

```bash
cairn doctor                # checks graphify and the agents; looks for uv if graphify is missing
cairn doctor path/to/repo   # also checks that repository's config and graph
```

It exits 0 when graphify is found and supported, and 3 when it is missing or
unsupported, with the fix printed (it also exits 3 for a path that is not a
directory or a `.cairn/config.toml` that does not load). Every other command except `--help` and
`--version` also exits 3 with the install hint in that case. Agent CLIs are
optional; without one, everything but the domain view and semantic search works.

Then run it:

```bash
cairn serve path/to/repo
```

## macOS quarantine

Files fetched by `curl` (the installer) or built from source carry no quarantine
flag, so Gatekeeper does not stop them. The binaries are not notarized. If you
download an archive with a browser, macOS quarantines it and may refuse to run
`cairn`. Prefer the installer, or check the archive's SHA-256 checksum against
the one on the release page, then clear the flag on the archive before unpacking it (or on the extracted
binary, if `tar` carried it over):

```bash
xattr -d com.apple.quarantine ./cairn-cli-*.tar.xz
```

## Uninstall

- Shell installer or `cargo install`: delete the `cairn` binary from the
  directory it was installed to (`which cairn` shows it), or run
  `cargo uninstall cairn-cli` if you used `cargo install`.
- graphify, if you no longer want it: `uv tool uninstall graphifyy`.
- Per-repository files (below) stay in each repository; delete them by hand.

## Where Cairn writes files

Cairn keeps no global data; everything is inside the repository you point it at.

- `graphify-out/`: graphify's graph for that repository (the directory follows
  `GRAPHIFY_OUT` when set).
- `.cairn/`: Cairn's own data. `.cairn/cairn.db` holds your progress and is kept
  out of git; `.cairn/cache/` holds cached lessons (do not commit it); `.cairn/bundle/` and
  `.cairn/plans/` are meant to be committed by a team lead.
