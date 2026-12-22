---
name: review-files
description: Use whenever you make or change something for the human to look at - an HTML page, a Markdown report or plan, an image, screenshot or PDF - and whenever you ask them on the board to review, view or open a file.
---

# Files for the human to review

Agent Command Board shows files named in board records as clickable chips that open them formatted (Markdown,
HTML, images, PDF) with a note box; the human's note comes back to you as a reply to your record.

- Name the file by its **full absolute path** in the record, e.g.
  `bb say <you> q "@human plan ready for review: C:\work\boards\Game\notes\1214-plan.md"`.
- One record can name several files; each gets its own chip.
- Put reports and plans in the board's `notes/` folder; screenshots next to them (`notes/1214-shot.png`).
- After asking, `bb wait <you>`: the review note arrives as a reply to your record id.
