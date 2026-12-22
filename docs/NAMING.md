# Name

The app is **Agent Command Board**; its command-line tool is `acb`. Versions up to 0.1.7 had a working name, "AI
Command Center", which other products already use.

| What | Value | Where |
| --- | --- | --- |
| shown name | Agent Command Board | `APP_NAME` in `crates/core/src/lib.rs`, `productName` and the window title in `app/src-tauri/tauri.conf.json`, `app/index.html` |
| program file | `agent-command-board` | `mainBinaryName` in `tauri.conf.json`, the binary in `app/src-tauri/Cargo.toml` |
| settings folder | `agent-command-board` | `APP_DIR` in `lib.rs` (a folder from before the rename is copied on first start) |
| command | `acb` | `CLI_NAME` in `lib.rs`, `externalBin` in `tauri.conf.json`, `app/scripts/sidecar.mjs` |
| app identifier | `io.github.agentcommandboard.desktop` | `identifier` in `tauri.conf.json` |

Making your own version of the app to share? Change these, so both can be installed side by side.
