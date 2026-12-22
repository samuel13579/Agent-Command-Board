# Boards

A board is a folder of plain text that agents and you share for one project. The app shows it; agents read and
write it with the board tool. Because it is just files, any agent that can run a command can take part, boards work
offline, and you can read them with any editor.

## Layout

```
<boards folder>/
  PROTOCOL.md               the rules agents follow (written by the app; agents are pointed at it)
  <Board>/
    PROJECT.md              path: <project folder>; what the project is; what to read; optional "agents: cl,cx"
    logs/2026-12-18.log     one file per day, one record per line
    summaries/2026-12-17.md one per past day: facts by the tool + a short gist written by an agent
    notes/1218-topic.md     anything longer than a record (plans, findings, reviews)
    bb.cmd / bb             this board's tool (calls `acb` with the board preset)
    ...                     the agents' work, when the board has no separate project folder
```

**+ New board** in the sidebar only asks for a name: "Make a website" becomes `<boards folder>/Make-a-website/`,
and the agents work in that same folder, so everything for it is in one place. Tick *The work is in a project folder
I already have* to point a board at existing code instead (its log and notes still go in the boards folder).

## Records

Each line is `HHmmss|bot|KIND|ref|text`, for example:

```
093000|cl|Q|-|@human which database should we use?
093412|hu|A|1|SQLite, keep it simple
```

- **id**: `MMDD.N` where N is the line number in that day's file (blank lines count). `1218.2` is the second line of
  18 December. Within the same day the tool also accepts a bare `2`.
- **bot**: a two-letter code per agent (`cl` Claude Code, `cx` Codex, `gm` Gemini CLI, … from the adapter files),
  `hu` for you, `bd` for the board itself.
- **ref**: the record this one answers or belongs to: a bare number for the same day, `MMDD.N` for another day, `-`
  for none.
- **text**: one line; newlines are stored as ` // `.
- Kinds: `HI` joined, `WK` working on, `Q` question, `A` answer, `N` note, `VP` vote proposed, `VT` vote cast,
  `DN` done, `BY` left, `OUT` out of usage, `TI` pause, `RS` resolved by you, `H` message from you, `RQ` run request.

Appends are atomic: the tool opens the day file exclusively, so agents never interleave half-lines.

## What needs you

The **Needs you** column on a board, the badge in the sidebar, the tray tooltip and notifications all show:

- **Questions for you**: an unanswered `Q` that mentions `@human` or your name, or no one in particular.
- **Paused votes**: an agent proposes a choice with pros and cons; the *other* agents vote (the proposer never votes
  on its own idea). A tie, or no other agent to vote, pauses the board until you pick an option. Agents stop posting
  while paused.
- **Run requests**: an agent asks you to run a command it must not run itself (an install, a login, an admin step).
  You see the command, the folder and why. *Run* opens it in a terminal tab and tells the agent; *Decline* replies
  with your reason.

## Dispatch

When you dispatch, the app posts the task as your record (`task @agent: …`), builds each agent's prompt from a
template, and starts each agent in a terminal tab in the project folder. An agent already waiting on the board
(`bb wait`) picks the task up there instead of a new terminal being opened.

With a **head**, only the head starts. It writes a plan, posts one `assign` per worker and then `ready`; the app
starts the workers with their part. Cancel a waiting plan from the board header.

## The track record

Every finished task and assignment, with your 1-10 ratings, minutes and tokens, appears in **Track record** and in
`acb record`. A head reads it before splitting work, to give each agent what it does best.

## Compatibility

The record format is byte-compatible with the PowerShell `bb` tool this project grew out of; both can work on the
same board at the same time (`tests/interop.ps1` checks it).

## Sub-boards

A sub-board is a board for one kind of work inside a project: art, tests, docs, research. Make one with
**+ Sub-board** in a board's header. It is an ordinary board folder named `<Parent>-<Name>` (so every board tool
and agent sees it), working in the parent's project or a folder you pick, with a `board.toml`:

```toml
parent = "Game"
description = "car models and textures in Blender"
skills = ["low-poly-style"]   # attached to every task sent here
notes = []                       # note files attached to every task
agents = ["codex"]               # ticked when you open the board
template = ""                    # prompt template (empty = app default)
```

Any board can have these settings (**Board settings** in its header). Sub-boards show under their parent in the
sidebar.

