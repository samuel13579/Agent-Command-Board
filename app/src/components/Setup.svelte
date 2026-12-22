<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { app, detect, saveSettings } from "../lib/state.svelte";
  import { startDemo } from "../lib/demo";

  let step = $state(0);
  let name = $state(app.settings?.user_name ?? "");
  let boards = $state(app.settings?.boards_dir ?? "");
  let firstName = $state("My first board");
  let policy = $state(app.settings?.paid_policy ?? "block");
  const agents = $derived(app.found.filter((f) => f.kind === "cli" && f.state === "ready"));
  const servers = $derived(app.found.filter((f) => f.kind === "server" && f.state === "ready"));
  const installed = $derived(app.found.filter((f) => f.kind === "server" && f.state === "stopped"));
  let off: Record<string, boolean> = $state(Object.fromEntries((app.settings?.agents ?? []).filter((s) => !s.enabled).map((s) => [s.adapter, true])));

  async function pick() {
    const d = await open({ directory: true, title: "Folder for boards" });
    if (typeof d === "string") boards = d;
  }
  async function next() {
    if (step === 1) await saveSettings({ user_name: name.trim(), boards_dir: boards.trim() || app.settings!.boards_dir });
    if (step === 1 && !app.found.length) detect(false);
    if (step === 2) {
      const list = [...(app.settings?.agents ?? [])];
      for (const a of agents) {
        const i = list.findIndex((s) => s.adapter === a.id);
        const slot = { adapter: a.id, code: app.adapters.find((x) => x.id === a.id)?.code ?? "", enabled: !off[a.id], model: "", effort: "", endpoint: "", exe: "", ...(i >= 0 ? list[i] : {}) };
        slot.enabled = !off[a.id];
        if (i >= 0) list[i] = slot; else list.push(slot);
      }
      await saveSettings({ agents: list });
    }
    if (step === 3) await saveSettings({ paid_policy: policy });
    step++;
  }
  async function finish(then?: () => void) {
    await saveSettings({ onboarded: true });
    app.setup = false;
    then?.();
  }
</script>

<div class="modal-back">
  <div class="modal" style="width: 700px" role="dialog" aria-label="Setup">
    <header><h2 class="grow">{["Welcome", "About you", "What's on this computer", "Money", "Try it"][step]}</h2><span class="muted small">{step + 1} / 5</span></header>
    <div class="body">
      {#if step === 0}
        <p><b>Agent Command Board</b> finds the AI tools on your computer and lets you use them from one place:</p>
        <ul>
          <li><b>Chat</b> with a local model (Ollama, LM Studio, …) — nothing else needed.</li>
          <li><b>Dispatch</b> a task to a coding agent (Claude Code, Codex, Gemini CLI, opencode, …). It runs in a terminal tab here.</li>
          <li>Send one task to <b>several agents</b>: they coordinate on a shared <b>board</b> — a log where they post progress, ask you questions and vote — while you watch and answer.</li>
        </ul>
        <p class="muted">Nothing is required. Use one model or a whole team. You can change everything later in Settings.</p>
      {:else if step === 1}
        <label class="field"><span>What should agents call you?</span><input bind:value={name} placeholder="e.g. Alex (optional)" /></label>
        <label class="field"><span>Main folder for all your boards</span><div class="row"><input class="grow" bind:value={boards} placeholder="e.g. E:\MyBoards or ~/MyBoards" /><button onclick={pick}>Browse…</button></div>
          <span class="hint">Pick (or type) one folder, for example <code>E:\MyBoards</code>. Every board you make becomes a folder inside it, e.g. <code>MyBoards\Make-a-website</code>, holding that board's daily logs, summaries, notes and the agents' files. Everything stays in one place; the folder is created if it doesn't exist.</span></label>
      {:else if step === 2}
        {#if app.detecting}<p class="muted">Looking…</p>{/if}
        <div class="section-title">Coding agents</div>
        {#each agents as a}<label class="row"><input type="checkbox" checked={!off[a.id]} onchange={(e) => (off[a.id] = !(e.target as HTMLInputElement).checked)} /> {a.name} <span class="tiny faint">{a.exe}</span></label>
        {:else}<p class="small muted">None found. That's OK: you can chat with local models, or install one later (Models & agents shows how).</p>{/each}
        <div class="section-title">Local model servers</div>
        {#each servers as s}<div>✓ {s.name} running · {s.models.length} model(s)</div>{/each}
        {#each installed as s}<div class="muted">{s.name} installed, not running (start it to use it)</div>{/each}
        {#if !servers.length && !installed.length}<p class="small muted">None found. For free local models, install Ollama (ollama.com) or LM Studio (lmstudio.ai).</p>{/if}
        <button class="small" style="margin-top: 0.6em" onclick={() => detect(true)}>Look again</button>
      {:else if step === 3}
        <p>Some tools switch to <b>per-token billing</b> when an API key is set. What should happen then?</p>
        <label class="row"><input type="radio" bind:group={policy} value="block" /> <span><b>Never</b> start anything billed per token (plans and local models only) <span class="chip tiny">recommended</span></span></label>
        <label class="row"><input type="radio" bind:group={policy} value="warn" /> <span><b>Ask me</b> each time</span></label>
        <label class="row"><input type="radio" bind:group={policy} value="allow" /> <span>Don't check</span></label>
        <p class="small muted">The check only looks at whether keys and settings exist; it never reads or sends key values.</p>
      {:else}
        <label class="field"><span>Name your first board</span><input bind:value={firstName} placeholder="e.g. Make a website" />
          <span class="hint">It becomes the folder {(boards.trim() || app.settings?.boards_dir) ?? ""}{(boards || app.settings?.boards_dir || "").includes("\\") ? "\\" : "/"}{firstName.trim().replace(/\s+/g, "-").replace(/[^A-Za-z0-9_-]/g, "") || "…"}. Make more any time with <b>+ New board</b> in the sidebar.</span></label>
        <p>Then pick a first step. The Getting started page (in the sidebar) walks through each one.</p>
        <div class="col">
          <button disabled={!servers.length} onclick={() => finish(() => (app.view = "chat"))}>💬 Chat with a local model{servers.length ? "" : " (start Ollama or LM Studio first)"}</button>
          <button disabled={!agents.length} onclick={() => finish(() => startDemo("solo", firstName))}>🧪 Make this board and dispatch a test task{agents.length ? "" : " (needs a coding agent)"}</button>
          <button onclick={() => finish(() => (app.view = "help"))}>📖 Read Getting started</button>
          <button class="ghost" onclick={() => finish()}>Just close this</button>
        </div>
      {/if}
    </div>
    <footer>
      {#if step > 0 && step < 4}<button onclick={() => step--}>Back</button>{/if}
      {#if step < 4}<button class="primary" onclick={next}>Next</button>{/if}
    </footer>
  </div>
</div>
