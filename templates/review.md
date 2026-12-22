{{user}} asks for a review: record {{task_id}} on board {{board}}. Board tool: `{{board_cmd}}`
`bb` below is short for that full path (it is not on your PATH).
What to review: {{task}}

1. Run `bb start` and `bb hi {{agent}} "review"`.
2. Read the work (files, the board records it names, the diff if it is a git repo). Do not change code unless the task says so.
3. Write your findings to the board's notes folder as MMDD-review.md: most important first, each with the file and line, what goes wrong and when, and a concrete fix. Check each one against the code before you list it, and mark what you could not check.
4. Post `bb done {{agent}} {{task_id}} "<count> findings: <path of the note>"` and `bb bye {{agent}} "..."`.
{{#if skills}}
Skills (read the ones that apply):
{{skills}}
{{/if}}
{{#if notes}}
Read first:
{{notes}}
{{/if}}
{{#if rules}}
Rules:
{{rules}}
{{/if}}
