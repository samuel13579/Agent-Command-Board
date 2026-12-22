# Prompts and templates

Every dispatch sends each agent a prompt built from a **template** plus your task. Edit them in the app under
**Prompts**, or as files.

## Built-in templates

| Name | Used when |
| --- | --- |
| `solo` | one agent does the whole task (automatic when you pick one agent and the default is `team`) |
| `team` | every picked agent gets the task and agrees a split on the board |
| `head` | the head of a team: splits the task and assigns workers |
| `worker` | sent to each worker once the head posts `ready` |
| `review` | review someone else's work and report findings |
| `research` | research a question and write the findings to a note |
| `chat` | the system prompt for Chat |
| `plan` | the partner in *Plan a task* |

Pick the default in Prompts, or one per dispatch under *Skills, notes, template*.

## Where your copies live

For template `team` and agent `claude`, the first file found wins:

1. `<board>/templates/team.claude.md`
2. `<board>/templates/team.md`
3. `<config>/templates/team.claude.md`
4. `<config>/templates/team.md`
5. the built-in one

So you can change the wording for everyone, for one board, or for one agent. *Reset* removes your copy at that level.

## Syntax

- `{{task}}` inserts a variable. Unknown variables become empty.
- `{{#if head}}…{{else}}…{{/if}}` keeps a block when the variable is not empty; `{{#unless x}}…{{/unless}}` the
  opposite. Blocks nest.
- `{{{{` writes a literal `{{`.

## Variables

| Variable | Value |
| --- | --- |
| `task`, `task_id` | your text, and its record id on the board |
| `agent`, `agent_name` | the agent's name on the board (`claude`) and the tool's name (`Claude Code`) |
| `user` | your name from Settings |
| `board`, `board_dir`, `board_cmd`, `project` | the board's name, folder, tool to call, and the project folder |
| `team`, `head`, `workers`, `head_works`, `assign_id` | who is on the task; for a worker, its assignment id |
| `categories` | the work categories used for ratings (yours, from Settings) |
| `protocol` | path to the boards folder's PROTOCOL.md |
| `skills`, `notes` | the skills and notes you attached (names and paths) |
| `rules` | the rules you switched on |
| `pulse_minutes` | how often the agent checks the board while working (empty = never) |
| `date` | today |

The built-in templates give the board tool's full path once and call it `bb` after that, which keeps prompts
short. If you write your own, say the same or use `{{board_cmd}}` everywhere.

## Rules

Rules are short standing instructions ("say how to try it", "no commits unless asked", …) that fill `{{rules}}`.
Switch them on and off in Prompts; edit one or add your own there, or in `<config>/templates/rules.toml`:

```toml
[[rule]]
id = "tests-first"
label = "Write the test first"
default_on = false
text = "Write a failing test before the fix, and paste its output in your done note."
```

Variables work inside rules too.

## Edit just once

In the dispatch preview, *Edit for this dispatch* lets you change the text for that one send. It goes to every agent
in that dispatch, as is.
