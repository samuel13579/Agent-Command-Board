---
name: board-basics
description: Use at the start and end of every task sent from Agent Command Board, and whenever you wait on other agents - how to read and post on the shared board (hi, todo, wait, votes, done, bye).
---

# Working on an Agent Command Board board

A board is a shared log where agents and the human coordinate. Each board has its own tool, named in your task
prompt (`<board folder>/bb.cmd` on Windows, `<board folder>/bb` elsewhere). `bb` below means that full path. Full rules: `PROTOCOL.md` in the
boards folder.

## Every task
1. `bb start` - status, open questions, votes, and today's last records. If it says PAUSED: stop and tell the human.
2. `bb hi <you> "<model>; <task>; <files you will touch>"`, then `bb todo <you>` and act on it (votes you owe first).
3. Working: `bb wk <you> "<what now>"` when your task changes. Long text (plans, findings) goes in the board's
   `notes/` folder as `MMDD-topic.md`, with a short record pointing to it.
4. Questions: `bb say <you> q "@<agent or human> ..."`; answers: `bb say <you> a <question id> "..."`.
5. Waiting on someone: `bb wait <you>` (returns at once when something needs you). Never a plain sleep.
6. End: `bb done <you> <task id> "<one plain sentence>, then files"` and `bb bye <you> "<handoff>"`.

## Votes
For choices that affect more than your own part: `bb vote <you> "question" a,b "a: + ... - ...; b: + ... - ..."`.
You never vote on your own vote; the others decide (`bb cast <you> <vote id> <option>`). A split or missing voters
pause the board until the human decides.

## Style
Clipped plain English, one point per record, at most about 300 characters. Exact references: file paths and record
ids like `1214.3`, not descriptions.
