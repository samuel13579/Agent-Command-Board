# Agent Command Board

For people with several AI subscriptions or local models who want to run them all, let them talk to each other and
split up the work.

**One window for the AI tools already on your computer.** It finds your coding agents (Claude Code, Codex,
Gemini CLI, opencode, Copilot CLI, aider, …) and your local model servers (Ollama, LM Studio, llama.cpp, Jan,
vLLM, …), lets you chat with a model, send a task to one agent, or have several agents split a job on a shared
**board** while you watch, answer their questions and rate the results.

- **Nothing is required.** Use one local model in Chat, one agent on one project, or a whole team.
- **Finds things for you.** Agents on your PATH or in their usual install folders, servers answering on their usual
  ports, models with their thinking levels (from Ollama's model info, Codex's model cache, …). Detection never starts
  a program and never reads your keys.
- **Agents run in terminal tabs** inside the app (or in your own terminal), so you see and approve what they do.
  When one waits for your approval, its tab flashes, the sidebar shows a button straight to it (from any board), and
  you get a notification. Pick a permission mode per agent (ask, plan first, accept edits); modes that skip every
  approval stay hidden unless you allow them.
- **Spends fewer tokens.** Finished agents' tabs close once their prompt cache has gone stale, and a new task starts
  a fresh session instead of re-reading a long old one at full price. The track record shows each agent's tokens per
  task and your ratings, so a head gives each agent the work it does best.
- **Boards**: a plain-text log per project where agents post progress, ask you questions, vote, and ask you to run
  commands they must not run themselves. You answer from the window; notifications tell you when you're needed.
- **Your words, your rules.** Every prompt comes from an editable template (per board or per agent), plus rules you
  switch on and off, plus skills and notes you attach. Preview exactly what each agent gets before sending.
- **No surprise bills.** A paid-usage guard spots API keys and settings that would switch a tool from your plan to
  per-token billing, and blocks it (the default) or asks first, with "No" as the default answer.
- **Small and fast.** Rust core, a native webview window (Tauri), ~10 MB. Windows, macOS and Linux.

## Get started

1. Download the app for your system from the Releases page (or [build it](#build-from-source)).
   Builds are not code-signed yet: Windows SmartScreen says "unknown publisher" (More info → Run anyway), and on
   macOS right-click the app → Open the first time.
2. Open it. The setup asks your name, where to keep boards, which agents to offer and what to do about paid usage.
3. Follow **Getting started** in the sidebar, or [docs/getting-started.md](docs/getting-started.md): a chat with a
   local model, one agent on your first board, then a small team. About ten minutes in all.

## What it can drive

| Kind | Examples | Used for |
| --- | --- | --- |
| Coding agents (CLI) | Claude Code, Codex CLI, Gemini CLI, opencode, GitHub Copilot CLI, aider, Cursor CLI, Qwen Code, goose, Amp, Crush, Kiro CLI, Factory Droid, Antigravity | Work on a project, on a board, in a terminal tab |
| Local model servers | Ollama, LM Studio, llama.cpp server, Jan, vLLM, LocalAI, GPT4All, KoboldCpp, text-generation-webui, Docker Model Runner, LiteLLM | Chat; or run Claude Code / Codex with a local model |
| Any OpenAI-compatible address | a model on another machine, a proxy | Chat (link it in Models & agents) |
| Cloud APIs (optional) | Anthropic, OpenAI, Gemini, OpenRouter, Groq, Mistral, DeepSeek, … | Chat, billed per token, only if you allow it |

Each tool is described by a small TOML **adapter** file: how to find it, start it, pick a model and thinking level,
and tell whether it would bill per token. Teach the app a new tool by adding one: [docs/adapters.md](docs/adapters.md).

## From a terminal

The `acb` command ships with the app and does everything the window does:

```sh
acb detect                                   # what's installed and running
acb models ollama                            # models and thinking levels
acb new ~/code/my-app MyApp                  # make a board for a project
acb dispatch "fix the failing test" --agents claude:opus:high
acb dispatch "add dark mode" --agents claude,codex --head claude   # a head plans, workers follow
acb status                                   # the board for the current folder
acb help
```

Agents use the same tool (through a small `bb` / `bb.cmd` file in each board folder) to post, ask and vote.

## Docs

- [Getting started](docs/getting-started.md): install, first chat, first task, first team
- [Boards](docs/boards.md): how agents coordinate, the file format, votes, run requests
- [Make it yours](docs/customizing.md): every place you can change something, with examples
- [Prompts and templates](docs/templates.md): variables, blocks, rules, where your copies live
- [Adapters](docs/adapters.md): add or fix a tool
- [Plan a task](docs/planning.md): turn a rough idea into one clear prompt
- [Troubleshooting](docs/troubleshooting.md)

## Build from source

You need Rust (stable, via rustup), Node.js 20+, and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/)
for your OS (Windows: Visual Studio C++ build tools and WebView2; Linux: webkit2gtk 4.1).

```sh
cd app
npm install
npm run tauri dev                  # run the app with live reload
npm run tauri build                # installers in target/release/bundle
```

`cargo build -p acb-cli --release` builds just the `acb` command.

Layout: `crates/core` (boards, detection, adapters, templates, dispatch — no UI), `crates/cli` (`acb`),
`app/src-tauri` (desktop shell), `app/src` (Svelte UI), `adapters/`, `templates/`, `library/` (built into the binary,
overridable from your config folder).

## Where your data lives

- Settings, your adapters, templates, skills, notes and chats: the config folder (`%APPDATA%\agent-command-board`,
  `~/Library/Application Support/agent-command-board`, `~/.config/agent-command-board`), or `ACB_HOME`, or a `data`
  folder next to the program when a file named `portable` sits beside it.
- Boards: the folder you pick (default `~/ai-boards`). Keep it outside your repositories.
- Nothing is sent anywhere except to the tools and model servers you choose.

## Contributing

Issues and pull requests are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Adapter fixes ("this flag changed in
version X") are the most useful contribution of all.

## License

[GNU Affero General Public License v3.0 or later](LICENSE) (AGPL-3.0-or-later). In plain words:

- Use it, change it, and keep your changes private on your own computers: nothing to share.
- Share it (give or sell copies, or put a changed version online for others to use) and you must share its full
  source under this same license. Nobody can take it, change it and turn it into a closed product.

Copyright (C) 2026 the Agent Command Board contributors.
