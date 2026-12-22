# Adapters

An adapter is a small TOML file that tells the app about one AI tool: how to find it, start it, pick its model and
thinking level, and tell whether it would bill per token. The built-in ones are in [`adapters/`](../adapters).

To add a tool or fix one, put a file in `<config>/adapters/` (Models & agents → *Edit adapter* does this for you).
A file with the same `id` as a built-in one replaces it. Please send fixes upstream too: tools change their flags
often, and an adapter fix helps everyone.

## A coding agent

```toml
id = "mytool"                 # also the agent's name on boards
name = "My Tool"
kind = "cli"                  # cli | server | api
code = "mt"                   # two letters, unique: the agent's id in board records
description = "What it is, in one line."
homepage = "https://example.com"
install = "npm install -g mytool"
cost = "subscription"         # subscription | api | local | mixed | free
verified = false              # true once the launch flags below were checked against the real tool

[detect]
commands = ["mytool"]                         # looked up on PATH
paths = ["~/.mytool/bin/mytool", "%LOCALAPPDATA%/MyTool/mytool.exe"]
version_args = ["--version"]                  # only if it prints a version WITHOUT starting anything

[launch]
interactive = ["{exe}", "{options}", "{prompt}"]   # what runs in the terminal tab
headless = ["{exe}", "run", "{options}", "{prompt}"]
model = ["--model", "{model}"]                     # becomes part of {options} when a model is picked
effort = ["--effort", "{effort}"]                  # same for the thinking level
prompt_mode = "arg"                                # arg: the prompt is an argument; type: typed in after start
env = { MYTOOL_THEME = "dark" }                    # extra environment ({endpoint} and {model} are filled in)
# Permission modes offered in the dispatch panel (first = the tool's own default). level: ask | plan | auto | unsafe.
# unsafe modes (skip every approval) are hidden unless Settings → Permissions allows them.
permissions = [
  { id = "default", label = "Ask before acting (default)", args = [], level = "ask" },
  { id = "plan", label = "Plan first", args = ["--mode", "plan"], level = "plan" },
  { id = "yolo", label = "Skip all approvals (risky)", args = ["--yolo"], level = "unsafe" },
]
# Extra regexes for this tool's "waiting for your approval" screen (common ones are built in).
approval_patterns = ['Allow this action\?']

[models]
efforts = ["low", "medium", "high"]               # thinking levels offered for every model
free_text_hint = "provider/model"                 # shown when there is no list: the user types a model
[[models.static]]
id = "big"
label = "Big model"
efforts = ["low", "high"]                          # optional: this model's own levels

[skills]
dir = "~/.mytool/skills"            # where the Library installs skills for it
project_dir = ".mytool/skills"
instructions_file = "AGENTS.md"     # the project file it reads

[paid]
env = ["MYTOOL_API_KEY"]            # set = it would bill per token
[[paid.files]]
path = "~/.mytool/config.json"
pattern = '"apiKey"\s*:'            # regex; a match = per-token billing is set up
why = "an API key is set in ~/.mytool/config.json"
```

Placeholders in launch lines: `{exe}` the program found, `{prompt}` the prompt, `{options}` the permission, model and
effort flags (nothing when neither is picked; placed after `{exe}` if the line has no `{options}`). In `env`, `{endpoint}`
and `{model}` are filled in, and an empty value removes that variable for the tool.

### Model lists

Besides `[[models.static]]`:

- `[models.json_file]`: read a file the tool keeps. Codex's model cache, for example:
  ```toml
  [models.json_file]
  path = "~/.codex/models_cache.json"
  list = "models"                 # the array
  id = "slug"
  label = "display_name"
  efforts = "supported_reasoning_levels.effort"   # array key, then the key inside each element
  filter_key = "visibility"
  filter_value = "list"
  sort_key = "priority"
  ```
- `command = ["{exe}", "models"]`: a command printing `id<TAB>label` lines. It runs only when the user clicks ↻ next
  to the model list, because some tools start a session to answer.

### Variants

`extends = "claude"` copies another adapter and changes only what the file sets. `uses_server = "ollama"` makes the
agent use a local model server: its model list comes from that server, and `{endpoint}` is the server's address.
`claude-local.toml` (Claude Code with a local model) is a good example.

## A model server

```toml
id = "myserver"
name = "My Server"
kind = "server"
cost = "local"

[detect]
commands = ["myserver"]    # only to say "installed, not running"; it is never run

[server]
base_url = "http://127.0.0.1:9000"
api = "openai"             # openai (OpenAI-compatible) or ollama
probe = "/v1/models"       # answering here = running
probe_key = ""             # a JSON key the answer must have, to be sure it's this server
models_path = "/v1/models"
chat_path = ""             # default /v1/chat/completions (or /api/chat for ollama)
```

For a server you only want to reach (another computer, a proxy), *Link another server* in Models & agents writes
this file for you.

## Rules for adapters

- Detection must never start anything: no `version_args` for a tool whose `--version` opens a session, and never a
  server's own commands (some start the server).
- Never put permission-skipping flags (`--dangerously-…`, `--yolo`, …) in a launch line. People turn those on
  themselves if they want them.
- Mark `verified = true` only after trying the flags on the real tool, and say which version in a comment.
