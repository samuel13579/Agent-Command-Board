# Make it yours

Everything here can be changed without touching the program's code. Your changes live in the config folder
(**Settings → Files** shows it) or in a board's own folder, so updating the app never overwrites them.

| I want to… | Where | File |
| --- | --- | --- |
| change the words agents get | Prompts | `<config>/templates/<name>.md` |
| add or switch off a standing rule | Prompts → Rules | `<config>/templates/rules.toml` |
| teach agents how I like something done | Library → Skills | `<config>/library/skills/<name>/SKILL.md` |
| give agents background to read | Library → Notes | `<config>/library/notes/*.md`, `<board>/notes/*.md` |
| add a tool or fix its flags | Models & agents → Edit adapter | `<config>/adapters/<id>.toml` |
| change what one board does | Board settings | `<board>/board.toml` |
| describe a project to agents | any editor | `<board>/PROJECT.md` |
| choose the kinds of work I rate | Settings → Work categories | `<config>/settings.json` |
| choose what may interrupt me | Settings | `<config>/settings.json` |
| change hotkeys, theme, text size | Settings | `<config>/settings.json` |

`<board>` is the board's folder inside your boards folder.

## A rule of your own

Rules are one-paragraph instructions added to every prompt. Put this in `<config>/templates/rules.toml`, then switch
it on in **Prompts → Rules**:

```toml
[[rule]]
id = "tests-first"
label = "Write the test first"
default_on = false
text = "Write a failing test before the fix, and paste its output in your done note."
```

A rule with the same `id` as a built-in one replaces it. [All variables](templates.md#variables) work in rules.

## A prompt for one board or one agent

The most specific file wins: this agent on this board, then this board, then this agent, then everyone, then the
built-in text. For example, `<board>/templates/team.codex.md` is only for Codex, only on that board. Start from the
built-in text in **Prompts**, and look at *Preview prompt* before you dispatch.

## A skill

A skill is a short how-to that an agent reads when it fits the task. Make one in **Library**, or by hand:

```markdown
---
name: release-notes
description: Use when writing release notes for this project - the format, the tone, and what to leave out.
---

# Release notes
1. Group changes by what the user sees, not by file.
2. One line each, present tense, no internal ids.
```

The description decides when an agent opens the skill, so say *when* to use it. Attach a skill to one task, pin it to
a board, or install it into an agent's own skills folder.

The starter skills are copied to your library once and are then yours to edit. An app update does not change your
copy: to get the newest version of one, delete its folder in the library and start the app again.

## A board for one kind of work

`board.toml` in a board's folder (or **Board settings**):

```toml
description = "docs only"
skills = ["release-notes"]
notes = ["C:/work/style-guide.md"]
agents = ["claude"]
template = "review"
```

## Fewer interruptions

In **Settings** you choose which kinds of events show a desktop notification, and which boards may show any. Muted
events still count in the sidebar, so nothing gets lost.

- `muted_notices`: any of `question`, `vote`, `runreq`, `done`, `out`, `low`, `approval`
- `muted_boards`: board names

## Another tool

Any coding agent with a command line, and any OpenAI-compatible server, can be added with one small file:
[Adapters](adapters.md).

## Several setups on one computer

Set `ACB_HOME` to another folder to run the app or `acb` with separate settings, templates and skills. To carry the
app on a USB stick, put an empty file named `portable` next to the program: it then keeps everything in `data` beside it.

## Changing the program itself

The UI is Svelte (`app/src`), the logic is Rust (`crates/core`). See [CONTRIBUTING.md](../CONTRIBUTING.md).
