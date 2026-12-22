---
name: prompt-planning
description: Use before starting or splitting a large task, and when writing a prompt or brief for another agent - how to turn a rough request into one clear prompt (goal, context, requirements, parts, done-when), and how to note what the task cost in tokens and time.
---

# Planning a large task and writing the prompt

## Before you start
1. Restate the goal in 2-3 lines: what is different for the user when you are done.
2. List what is unclear. If an answer would change the plan, ask now (one message, numbered questions,
   each with the default you would pick). If not, pick the default and write it down as an assumption.
3. Look before you plan: find the files that matter (search, do not read everything) and note them.

## The prompt (for another agent, or for yourself)
Use these headings, in this order. Leave a heading out only when it truly has nothing.

- **Goal** - one paragraph, in the user's words.
- **Context** - project folder, the files and functions involved, what exists today, decisions already made.
- **Requirements** - numbered and testable ("the button saves", not "improve saving").
- **Out of scope / do not touch** - files, behaviour, data that must not change.
- **Parts** - when the work splits: one bullet per part with its goal, the files it owns (never one file in
  two parts) and the interface between parts (function names, events, file formats).
- **Done when** - commands to run and what to click and see. Someone who was not in the conversation must be
  able to check it.
- **Risks / open questions** - anything that deletes, costs money, needs a login or admin rights.

Write for a capable reader who saw none of the conversation: specific names and paths, no filler, no
"as discussed".

## Keep it lean
- A prompt every agent receives is paid for once per agent: 3 agents x 4k tokens = 12k before any work.
  Put long background in a note in the board's `notes/` folder and point to it instead of pasting it.
- Point to files by path; do not paste file contents into the prompt.

## Note what it cost
When you finish, write one line on the board (or in your notes) with: task id, minutes, tokens used
(the `token-usage` skill or your CLI's usage command), lines changed, and one sentence on what made the task
expensive or cheap. Over time this shows which kinds of prompts give good work for their size.
