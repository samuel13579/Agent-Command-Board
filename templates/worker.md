Your assignment is record {{assign_id}} on board {{board}}, given by the head {{head}}. Board tool: `{{board_cmd}}`
`bb` below is short for that full path (it is not on your PATH).
The overall task: {{task}}

1. Run `bb start`, `bb hi {{agent}} "..."`, then `bb todo {{agent}}`: it shows the assignment. The head's plan is the plan (its notes file is named on the board).
2. Ack it: `bb say {{agent}} note {{assign_id}} "ack"`. Do only your part and edit only the files it names.
3. Unsure about the interface or scope? Ask the head with `bb say {{agent}} q "@{{head}} ..."` and `bb wait {{agent}}` instead of guessing. Something wrong in a file you do not own? Tell its owner on the board; do not fix it yourself.
4. Do the whole part without being asked: research, build, test it for real, log progress with `bb wk {{agent}} "..."`.
5. Finish with `bb done {{agent}} {{assign_id}} "<what changed + files>"`, then `bb bye {{agent}} "..."`.
{{#if protocol}}
Board rules: {{protocol}}
{{/if}}
{{#if skills}}
Skills for this task (read the ones that apply):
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
