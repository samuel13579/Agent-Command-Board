# Instructions for AI agents (Claude, Codex, Antigravity, ...)

## Rebuild + new version after every change (required)
This is for work in the maintainer's own copy. Preparing a pull request from a fork? Skip this section and the
next: do not raise the version, run the checks in CONTRIBUTING.md instead.

When you change anything that ends up in the app (Rust in `crates/` or `app/src-tauri/`, the UI in `app/src/`,
`adapters/`, `templates/`, `library/`), finish your task by running, from the repo root:

    powershell -ExecutionPolicy Bypass -File scripts\rebuild.ps1 -Note "<what changed, one line>" -By <your name>

It bumps the patch version (0.1.2 -> 0.1.3) in `Cargo.toml`, `app/package.json`, `app/package-lock.json` and
`app/src-tauri/tauri.conf.json`, runs `npm run check`, builds the app and installers into `target\`, and adds a line
to `CHANGELOG.md`. The sidebar of the app shows the version (bottom left), so the human can see the change landed.

- Do not edit the version numbers by hand, and do not build only into a private `target-*` folder: the human runs
  `target\release\agent-command-board.exe`, so a build anywhere else never reaches them.
- There is ONE exe: `target\release\agent-command-board.exe` (the Start Menu shortcut points to it). Never build into
  `target-*` or leave other copies; older installers in `bundle\` are pruned by the script.
- A running app is not stopped: the script moves its exe aside and builds the new one. Say in your done post:
  "v<new> built; restart the app to see it".
- Several agents on one task: only the last one to finish (or the head) runs it, once, after all parts are in.
- If the check or build fails, fix it and run again with `-NoBump` (the version was already raised).
- Use `-Part minor` for a big feature set, `-Install` to also update the installed copy (only if it is not running).
- Docs-only changes (`docs/`, `README.md`) need no rebuild.
- Put the new version in your board done post, e.g. `v0.1.3: ...`.

## One version only
- The only valid build is the version in `Cargo.toml` = `CHANGELOG.md` top line = `target\release\agent-command-board.exe`
  (its file version) = the sidebar. Check before you start and before you say done: `findstr /b "version" Cargo.toml`.
- Before editing, see if the last session died mid-task: any file in `app/src`, `app/src-tauri`, `crates`, `adapters`,
  `templates`, `library` newer than the exe means an unbuilt change. Finish it with `scripts\rebuild.ps1` (new version,
  or `-NoBump` if the bump already happened and only the build failed). Never leave a bumped version without a build.
- `bundle\` holds only the installers of the current version; no `*.old-*`, no `target-*`, no exe copies elsewhere.
- Every build gets a board post (`DN ... v<new>: ...`). If a build has no board post, post one before you finish.

## Other rules
- Nothing private in the repo: no real names, home-folder paths, private project names or keys, also not in
  comments, tests, examples or CHANGELOG notes. Check: `node scripts/check-public.mjs` (rebuild.ps1 runs it too).
- No commits unless the human asks. Never auto-approve agent permissions (no `--dangerously-*` / `--yolo`).
- Frontend checks: `cd app`, `npm run check`, `npm run build`. Keep `crates/` and `app/src-tauri/` in sync with
  `app/src/lib/api.ts`.
- Keep the board file format byte-compatible with the existing `bb` tool (see `docs/boards.md`).
