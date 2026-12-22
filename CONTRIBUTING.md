# Contributing

Thanks for helping. The most useful contributions, in order:

1. **Adapter fixes**: a tool changed its flags, a model list moved, a new thinking level. Edit the file in
   `adapters/`, say which version of the tool you checked in a comment, set `verified = true`.
2. **New adapters** for tools people use (see [docs/adapters.md](docs/adapters.md)).
3. Bug reports with the OS, the app version, and what `acb doctor` prints.
4. Features: open an issue first so we can agree on the shape.

## Build and test

```sh
cd app
npm install
npm run check
npm run build
npm run sidecar          # once: builds the acb tool the app bundles; without it the app does not compile
cargo test --workspace
npm run tauri dev
```

On Windows, `tests/interop.ps1` checks that `acb` and the original PowerShell board tool read and write boards the
same way. It needs that older tool's folder (`-Tool <folder>`), which is not in this repo: skip it if you don't have it.

## Before you push

```sh
node scripts/check-public.mjs
```

It looks for home-folder paths, e-mail addresses, keys and your login name. Put other words you never want to
publish (your name, private project names) in `.private-words`, one per line; git ignores that file.
Do not raise the version in a pull request: that happens when a release is made.

## Ground rules

- Detection never starts programs or servers and never reads secret values: only PATH, files, ports and whether an
  environment variable is set.
- Nothing that bills per token runs without passing the paid-usage guard.
- No permission-skipping flags in built-in adapters.
- The board file format stays compatible (see [docs/boards.md](docs/boards.md)).
- Plain words in the UI: the app is for people who are not tool experts.

By contributing you agree your work is licensed under the project's license, AGPL-3.0-or-later (see LICENSE).
