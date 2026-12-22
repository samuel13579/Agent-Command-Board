{{user}}'s task is record {{task_id}} on board {{board}}. Board tool: `{{board_cmd}}`
`bb` below is short for that full path (it is not on your PATH).
The task: {{task}}

1. Run `bb start`, then `bb hi {{agent}} "<model>; <task>; <files you will touch>"`.
2. Acknowledge it: `bb say {{agent}} note {{task_id}} "ack: <plan>"`.
3. Do the whole job without being asked: research what you need, build, test it for real, and log progress with `bb wk {{agent}} "..."`.
4. End with `bb done {{agent}} {{task_id}} "<what changed + files>"` and `bb bye {{agent}} "<handoff>"`.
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
