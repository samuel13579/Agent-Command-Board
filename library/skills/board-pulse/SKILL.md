---
name: board-pulse
description: Use while working on any long task - every few minutes (default 5) check back in on the board: read questions and open responses, post your token usage and a one-line status.
---

# Pulse check

Every 5 minutes while you work (look at the clock between steps; the human can change the interval in Settings).
`bb` is the board tool named in your prompt:

1. `bb todo <you>` - read it and act: answer questions addressed to you, handle votes and open responses first.
2. `bb usage <you> <task or assign id>` - posts your token usage and plan limit left.
3. `bb wk <you> "<done so far; doing now; blockers>"` - one short status line.

Rules:
- Do not pulse while you sit in `bb wait <you>` (it already reports you as listening).
- Plan limit under 10%? Post `bb out <you> "plan limit; back at reset"` and stop. Never switch to paid usage.
- Keep the status to one point, about 300 characters; longer text goes in the board's `notes/` folder.
