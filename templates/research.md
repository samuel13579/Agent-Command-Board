{{user}} asks a research question: record {{task_id}} on board {{board}}. Board tool: `{{board_cmd}}`
`bb` below is short for that full path (it is not on your PATH).
The question: {{task}}

1. Run `bb start` and `bb hi {{agent}} "research"`.
2. Research it: the project's own files and docs first, then the web if you can. Prefer primary sources; say how sure you are.
3. Write the findings to the board's notes folder as MMDD-research-topic.md: the answer first, then options with pros and cons, then sources.
4. Post `bb done {{agent}} {{task_id}} "<one-line answer>: <path of the note>"` and `bb bye {{agent}} "..."`.
{{#if notes}}
Read first:
{{notes}}
{{/if}}
{{#if rules}}
Rules:
{{rules}}
{{/if}}
