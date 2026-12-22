# Plan a task

Big tasks go better when the goal, the limits and the split are clear before any agent starts.
**Plan a task** (sidebar) is a conversation for exactly that.

1. Pick which agent to ask (any installed CLI with a one-shot mode: Claude Code, Codex, Gemini...). It runs
   on your subscription, like a dispatch; with Subscription-only on, anything that would bill per token is refused.
2. Pick the board: the agent may read that board's project folder to ask better questions (it changes nothing).
3. Describe the task. The AI restates the goal and asks up to 5 questions, each with a suggested default.
   Answer, or reply "defaults are fine".
4. Press **Build the prompt**. You get one prompt with Goal, Context, Requirements, Out of scope, Parts that can
   run in parallel, Done when, and Risks. Edit it on the right.
5. **Send to Dispatch** puts it in the board's Dispatch box; **Save as note** keeps it in the library notes so
   you can attach it to any dispatch.

## Numbers shown
- *prompt tokens*: size of the prompt (about 4 characters per token).
- *for N agents*: every agent receives the prompt, so the cost repeats per agent. Move long background into a
  note and point to it.
- *spent planning*: tokens sent and received during the conversation (each turn re-sends the whole talk).
- The chips show which of the main sections the prompt has.

Change how the planner behaves in **Prompts > plan**. The `prompt-planning` skill teaches agents the same
format when they write briefs for each other.

## Track record metrics
**Track record** now shows totals for whatever the filter matches (a board, an agent, a category): pieces of
work, tokens, tokens per piece, agent minutes, how much you rated; average minutes and tokens per kind of work;
and tokens per day. The work table has Tokens and Code (lines changed) columns.
