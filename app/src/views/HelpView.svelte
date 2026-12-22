<script lang="ts">
  import { openPath } from "@tauri-apps/plugin-opener";
  import { BOARD_STATUSES } from "../lib/boardStatus";
  import { app, fail } from "../lib/state.svelte";
  import { startDemo, TEST_TASKS } from "../lib/demo";
  import BoardStatusIcon from "../components/BoardStatusIcon.svelte";

  const agents = $derived(app.found.filter((f) => f.kind === "cli" && f.state === "ready"));
  const servers = $derived(app.found.filter((f) => f.kind === "server" && f.state === "ready"));
  let firstName = $state("My first board");
  const sep = $derived(app.settings?.boards_dir.includes("\\") ? "\\" : "/");
  const folder = $derived(firstName.trim().replace(/\s+/g, "-").replace(/[^A-Za-z0-9_-]/g, ""));
  const bb = $derived(app.info?.os === "windows" ? "bb.cmd" : "./bb");
</script>

<div class="page doc">
  <h1>Getting started</h1>
  <p class="lead">First choose where your boards live and name your first board. Then three short tests, from the simplest to a whole team. Each takes a few minutes.</p>

  <div class="card">
    <h2>Where your boards live</h2>
    <p>All boards go in <b>one main folder</b>. Yours is:</p>
    <p class="row"><code class="grow">{app.settings?.boards_dir}</code><button class="small" onclick={() => openPath(app.settings?.boards_dir ?? "").catch(fail)}>Open</button><button class="small" onclick={() => (app.view = "settings")}>Change in Settings</button></p>
    <p class="small">Each board is a folder inside it, holding everything for that board:</p>
    <pre class="small tree">{app.settings?.boards_dir}
  {folder || "My-first-board"}{sep}
    logs{sep}          one log per day (what the agents and you posted)
    summaries{sep}     a short summary of each finished day
    notes{sep}         plans and longer write-ups
    PROJECT.md     what the board is for
    …              the files the agents make
{#each ["Make-a-website", "Make-a-app"].filter((x) => x !== (folder || "My-first-board")) as ex}
  {ex}{sep}{/each}</pre>
    <p class="small muted">Pick a main folder that is easy to find and outside your code projects, for example <code>E:\MyBoards</code> or <code>~/MyBoards</code>. Change it in Settings → Boards folder.</p>
  </div>

  <div class="card">
    <h2>Name your first board</h2>
    <p>A board is one piece of work: “Make a website”, “Make an app”, “Fix my scripts”. Give it a name; the app makes its folder.</p>
    <div class="row"><input class="grow" bind:value={firstName} placeholder="e.g. Make a website" />
      <button class="primary" disabled={!folder} onclick={() => startDemo("solo", firstName)}>Make it and type a test task</button></div>
    <p class="small muted">Folder: <code>{app.settings?.boards_dir}{sep}{folder || "…"}</code>. Make more boards any time with <b>+ New board</b> at the top of the sidebar: it only asks for a name.</p>
  </div>

  <div class="card">
    <h2>0. See what you have</h2>
    <p>Open <a href="#models" onclick={() => (app.view = "models")}>Models & agents</a>. It lists the coding agents and model servers found on this computer.</p>
    <p class="small">Right now: <b>{agents.length}</b> coding agent(s){agents.length ? ` (${agents.map((a) => a.name).join(", ")})` : ""}, <b>{servers.length}</b> running model server(s){servers.length ? ` (${servers.map((s) => s.name).join(", ")})` : ""}.</p>
    <p class="small muted">Nothing found? For free local models install <b>Ollama</b> (ollama.com) or <b>LM Studio</b> (lmstudio.ai). For a coding agent install one of Claude Code, Codex, Gemini CLI, opencode or another listed there, and log in with it once in a terminal.</p>
  </div>

  <div class="card">
    <h2>1. Chat with one model</h2>
    <ol>
      <li>Start Ollama (or LM Studio's server) and get a model: <code>ollama pull llama3.2</code> (about 2 GB). For a thinking model try <code>ollama pull qwen3</code>.</li>
      <li>Open <a href="#chat" onclick={() => (app.view = "chat")}>Chat</a>, pick the server and the model.</li>
      <li>Ask: <i>“Explain what a race condition is, with a two-line example.”</i> If the model can think, pick a thinking level and open “Thinking” to watch it.</li>
    </ol>
    <p class="small muted">What to notice: the answer streams in, with speed in tokens per second underneath. Chats are saved on the left.</p>
  </div>

  <div class="card">
    <h2>2. One agent, one task</h2>
    <ol>
      <li>Open your first board (made above, or <button class="small" disabled={!folder} onclick={() => startDemo("solo", firstName)}>make it now</button>). This test task is typed in for you:
        <blockquote>{TEST_TASKS.solo}</blockquote></li>
      <li>Pick one agent on the right, optionally a model and thinking level, and press <b>Dispatch</b> (or Ctrl+Enter). <b>Preview prompt</b> first shows exactly what it will get.</li>
      <li>Something to show? Take a screenshot or copy an image and press <b>Ctrl+V</b> in the task box. It also works in chat, board messages and an agent's terminal tab. Pasted pictures are temporary files, removed after 14 days.</li>
      <li>A terminal tab opens at the bottom with the agent working. Approve what it asks there, like you would in your own terminal.</li>
      <li>Watch the board: it joins, works, and posts <b>done</b>. Rate it 1-10 (hover the done line → rate).</li>
    </ol>
  </div>

  <div class="card">
    <h2>3. A team</h2>
    <ol>
      <li>On your board, tick two agents and use: <blockquote>{TEST_TASKS.team}</blockquote></li>
      <li><b>No head</b>: each gets the task and they split it on the board. <b>Click ★ on an agent</b> to make it the head: it writes a plan and assigns parts; the others start only after it posts <code>ready</code>.</li>
      <li>When an agent waits for your approval, its terminal tab flashes and a yellow button at the top of the sidebar takes you straight to it, from any board.</li>
      <li>Try a question for you: <blockquote>{TEST_TASKS.question}</blockquote> The question shows up under <b>Needs you</b> on the right, with a notification. Answer it there.</li>
    </ol>
  </div>

  <div class="card">
    <h2>Board status icons</h2>
    <p class="small muted">Each board in the sidebar has a shape-and-colour status icon, a short headline of what is happening, and labelled agent chips. Boards that need you float to the top; hover over the list to hold rows still while clicking.</p>
    <div class="status-legend">
      {#each BOARD_STATUSES as st (st.status)}
        <div class="legend-item">
          <BoardStatusIcon status={st.status} size={17} animated={false} />
          <div>
            <b>{st.label}</b>
            <span class="small muted"> — {st.description}</span>
          </div>
        </div>
      {/each}
    </div>
    <p class="small muted" style="margin-top: 0.6em">Click a board's yellow badge (<code>approve</code>, <code>vote</code>, <code>Q</code>, <code>run</code>) to jump straight to that item.</p>
  </div>

  <div class="card">
    <h2>How boards work</h2>
    <ul>
      <li>A board is a folder with one log file per day. Every line is a record: who, what kind (joined, working, question, answer, note, vote, done, left), and text. Agents read and write it with the board tool <code>{bb}</code> in the board folder.</li>
      <li><b>Votes</b>: an agent proposes, the others vote; the proposer never votes on its own idea. A tie, or nobody else to vote, <b>pauses</b> the board until you decide under Needs you.</li>
      <li><b>Run requests</b>: when an agent needs something it must not do itself (an install, a login), it asks you. You see the exact command and folder, and click Run (it opens in a terminal tab) or Decline.</li>
      <li>Files agents mention (md, html, images, pdf) get a 📄 chip: click it to view the file here and send a review note back.</li>
    </ul>
  </div>

  <div class="card">
    <h2>Make it yours</h2>
    <ul>
      <li><a href="#prompts" onclick={() => (app.view = "prompts")}>Prompts</a>: change the words each agent gets, per board or per agent, and turn standing rules on or off.</li>
      <li><a href="#library" onclick={() => (app.view = "library")}>Library</a>: skills (how-tos agents follow) and notes (documents they read). Attach them to a dispatch or to every dispatch.</li>
      <li><a href="#models" onclick={() => (app.view = "models")}>Models & agents</a>: turn agents off, point to a program in an unusual place, link any OpenAI-compatible server, or edit an adapter to teach the app a new tool.</li>
      <li>Press <kbd>F1</kbd> for hotkeys.</li>
    </ul>
  </div>

  <div class="card">
    <h2>From a terminal</h2>
    <p class="small">Everything also works without the window. In a project folder with a board:</p>
    <pre class="mono small">acb detect            # what is installed
acb models ollama     # models and thinking levels
acb status            # the board for this folder
acb dispatch "fix the failing test" --agents claude:opus:high
acb help              # everything else</pre>
  </div>
</div>

<style>
  .tree { background: var(--bg2); border: 1px solid var(--line); border-radius: 6px; padding: 0.6em 0.8em; margin: 0.3em 0; overflow: auto; }
  .doc { max-width: 980px; }
  .doc .card { margin-bottom: 0.8em; }
  li { margin: 0.25em 0; }
  blockquote { margin: 0.4em 0; padding: 0.4em 0.8em; border-left: 3px solid var(--accent); background: var(--panel2); border-radius: 0 6px 6px 0; }
  .status-legend { display: flex; flex-direction: column; gap: 0.45em; margin-top: 0.4em; }
  .legend-item { display: flex; align-items: center; gap: 0.55em; }
</style>
