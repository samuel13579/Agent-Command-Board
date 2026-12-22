<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { api, type AgentSlot, type Found, type LinkServer, type Probe } from "../lib/api";
  import { ask, app, detect, fail, saveSettings, toast } from "../lib/state.svelte";
  import { bytes } from "../lib/util";

  let link: LinkServer = $state({ name: "", base_url: "http://127.0.0.1:8080", api: "openai", key_env: "", paid: false });
  let probe: Probe | null = $state(null);
  let editing: { text: string; path: string } | null = $state(null);
  let showMissing = $state(false);

  const byKind = (k: string) => app.found.filter((f) => f.kind === k);
  const agents = $derived(byKind("cli"));
  const servers = $derived(byKind("server"));
  const apis = $derived(byKind("api"));
  const ad = (id: string) => app.adapters.find((a) => a.id === id);

  function slot(id: string): AgentSlot {
    return app.settings?.agents.find((s) => s.adapter === id) ?? { adapter: id, code: ad(id)?.code ?? "", enabled: true, model: "", effort: "", endpoint: "", exe: "" };
  }
  async function setSlot(id: string, patch: Partial<AgentSlot>) {
    const list = [...(app.settings?.agents ?? [])];
    const i = list.findIndex((s) => s.adapter === id);
    const next = { ...slot(id), ...patch };
    if (i >= 0) list[i] = next; else list.push(next);
    await saveSettings({ agents: list });
    if (patch.exe !== undefined) detect(false);
  }
  async function setEndpoint(id: string, url: string) {
    const e = { ...(app.settings?.endpoints ?? {}) };
    if (url.trim()) e[id] = url.trim(); else delete e[id];
    await saveSettings({ endpoints: e });
    detect(false);
  }
  async function test() {
    probe = null;
    try { probe = await api.testServer(link); } catch (e) { fail(e); }
  }
  async function doLink() {
    try {
      await api.linkServer(link);
      app.adapters = await api.listAdapters();
      toast(`Linked ${link.name}.`, "ok");
      link = { name: "", base_url: "http://127.0.0.1:8080", api: "openai", key_env: "", paid: false };
      probe = null;
      detect(false);
    } catch (e) { fail(e); }
  }
  async function edit(id: string) {
    try { const [text, path] = await api.adapterText(id); editing = { text, path }; } catch (e) { fail(e); }
  }
  async function saveEdit() {
    if (!editing) return;
    try { const f = await api.saveAdapterText(editing.text); app.adapters = await api.listAdapters(); toast(`Saved ${f}`, "ok"); editing = null; detect(false); } catch (e) { fail(e); }
  }
  async function remove(id: string) {
    if (!(await ask(`Remove ${ad(id)?.name}? (only the adapter file you added)`, { yes: "Remove", no: "Keep", danger: true }))) return;
    try { await api.removeAdapter(id); app.adapters = await api.listAdapters(); detect(false); } catch (e) { fail(e); }
  }
  function chat(f: Found, model = "") {
    app.chatTarget = { server: f.id, model };
    app.view = "chat";
  }
  const stateChip = (f: Found) => f.state === "ready" ? (f.kind === "server" ? ["ok", "running"] : f.kind === "api" ? ["ok", "key set"] : ["ok", "found"]) : f.state === "stopped" ? ["warn", "not running"] : ["", "not installed"];
</script>

<div class="page">
  <div class="row"><h1 class="grow">Models & agents</h1>
    <button onclick={() => detect(true)} disabled={app.detecting}>{app.detecting ? "Looking…" : "Detect again (with versions)"}</button></div>
  <p class="lead">Everything AI this computer can run, found automatically. Nothing here is required: use one local model in Chat, one coding agent on a board, or a whole team. Detection only looks at your PATH, install folders and local ports; it never starts anything or reads your keys.</p>

  <div class="section-title">Coding agents <span class="faint">· work on boards, in terminal tabs</span></div>
  <div class="grid2">
    {#each agents.filter((f) => f.state === "ready") as f (f.id)}
      {@const a = ad(f.id)}
      {@const s = slot(f.id)}
      {@const srv = a?.uses_server ? app.found.find((x) => x.id === a.uses_server) : undefined}
      <div class="card">
        <div class="row"><b class="grow">{f.name}</b>
          {#if srv && srv.state !== "ready"}<span class="chip warn" title="Offered in Dispatch once {srv.name} runs">needs {srv.name} running</span>{:else}<span class="chip {stateChip(f)[0]}">{stateChip(f)[1]}</span>{/if}</div>
        <div class="small muted">{a?.description}</div>
        <div class="tiny faint mono ellipsis" title={f.exe ?? ""}>{f.exe}{f.version ? ` · ${f.version}` : ""}</div>
        <div class="row wrap small" style="margin-top: 0.4em">
          <label><input type="checkbox" checked={s.enabled} onchange={(e) => setSlot(f.id, { enabled: (e.target as HTMLInputElement).checked })} /> offer in Dispatch</label>
          <span class="chip">{a?.cost === "subscription" ? "your plan" : a?.cost === "local" ? "local" : a?.cost === "api" ? "pay per token" : "depends on setup"}</span>
          {#if !f.verified}<span class="chip warn" title="Launch flags not checked by maintainers yet: tell us if it misbehaves">unverified flags</span>{/if}
          {#if a?.uses_server}<span class="chip">uses {a.uses_server}</span>{/if}
        </div>
        <div class="row" style="margin-top: 0.4em">
          <button class="small" onclick={() => edit(f.id)}>Edit adapter</button>
          {#if a?.homepage}<button class="small ghost" onclick={() => openUrl(a.homepage)}>Homepage</button>{/if}
          {#if a && !a.source.startsWith("built-in:")}<button class="small danger" onclick={() => remove(f.id)}>Remove</button>{/if}
        </div>
      </div>
    {:else}
      <div class="muted">No coding agents found. Install one below (Claude Code, Codex, Gemini CLI, opencode…), or point to its program if it is installed somewhere unusual.</div>
    {/each}
  </div>
  <button class="ghost small" style="margin-top: 0.5em" onclick={() => (showMissing = !showMissing)}>{showMissing ? "▾" : "▸"} {agents.filter((f) => f.state !== "ready").length} more agents you could install</button>
  {#if showMissing}
    <div class="grid2" style="margin-top: 0.5em">
      {#each agents.filter((f) => f.state !== "ready") as f (f.id)}
        {@const a = ad(f.id)}
        <div class="card">
          <div class="row"><b class="grow">{f.name}</b>{#if a?.homepage}<button class="small ghost" onclick={() => openUrl(a.homepage)}>Homepage</button>{/if}</div>
          <div class="small muted">{a?.description}</div>
          {#if a?.install}<div class="small">Install: <code>{a.install}</code></div>{/if}
          <label class="small row" style="margin-top: 0.4em">Installed elsewhere? <input class="grow" placeholder="full path to the program" value={slot(f.id).exe} onchange={(e) => setSlot(f.id, { exe: (e.target as HTMLInputElement).value })} /></label>
        </div>
      {/each}
    </div>
  {/if}

  <div class="section-title">Local model servers <span class="faint">· chat with them, or drive Claude Code / Codex with a local model</span></div>
  <div class="col">
    {#each servers.filter((f) => f.state !== "missing" || ad(f.id)?.id.startsWith("custom-")) as f (f.id)}
      {@const a = ad(f.id)}
      <div class="card">
        <div class="row"><b>{f.name}</b><span class="chip {stateChip(f)[0]}">{stateChip(f)[1]}</span>
          <span class="small muted grow ellipsis">{f.detail}</span>
          {#if f.state === "ready"}<button class="small" onclick={() => chat(f)}>Chat</button>{/if}
          <button class="small ghost" onclick={() => edit(f.id)}>Edit</button>
          {#if a && !a.source.startsWith("built-in:")}<button class="small danger" onclick={() => remove(f.id)}>Remove</button>{/if}
        </div>
        <label class="small row" style="margin-top: 0.3em">Address <input style="width: 260px" value={app.settings?.endpoints[f.id] ?? ""} placeholder={a?.server?.base_url} onchange={(e) => setEndpoint(f.id, (e.target as HTMLInputElement).value)} /></label>
        {#if f.models.length}
          <table class="models small">
            <thead><tr><th>Model</th><th>Thinking</th><th>Can do</th><th>Size</th><th></th></tr></thead>
            <tbody>
              {#each f.models as m}
                <tr><td class="mono">{m.id}</td><td>{m.efforts.join(" / ") || "—"}</td><td>{m.capabilities.join(", ")}</td><td>{bytes(m.size)}</td><td><button class="small ghost" onclick={() => chat(f, m.id)}>Chat</button></td></tr>
              {/each}
            </tbody>
          </table>
        {:else if f.state === "ready"}
          <div class="small muted">Running, but no models yet. {f.id === "ollama" ? "Get one with: ollama pull llama3.2" : "Load or download a model in the app."}</div>
        {:else}
          <div class="small muted">Installed but not running. Start it yourself (the app never starts servers for you), then Detect again.</div>
        {/if}
      </div>
    {/each}
    <details>
      <summary class="small muted">{servers.filter((f) => f.state === "missing" && !f.id.startsWith("custom-")).length} other servers this app knows about</summary>
      <div class="grid2" style="margin-top: 0.5em">
        {#each servers.filter((f) => f.state === "missing" && !f.id.startsWith("custom-")) as f}
          <div class="card small"><b>{f.name}</b> <span class="muted">· {ad(f.id)?.server?.base_url}</span><div class="muted">{f.detail}</div></div>
        {/each}
      </div>
    </details>
  </div>

  <div class="section-title">Link another server</div>
  <div class="card">
    <p class="small muted" style="margin-top: 0">Any OpenAI-compatible address works: a model on another computer, a proxy, a server not listed above.</p>
    <div class="row wrap">
      <input bind:value={link.name} placeholder="Name (e.g. Desk PC Ollama)" />
      <input style="width: 280px" bind:value={link.base_url} placeholder="http://192.168.1.20:11434" />
      <select bind:value={link.api}><option value="openai">OpenAI-compatible</option><option value="ollama">Ollama API</option></select>
      <input bind:value={link.key_env} placeholder="key variable name (optional)" title="Name of an environment variable holding its key. The key itself is never stored." />
      <label class="small"><input type="checkbox" bind:checked={link.paid} /> bills per token</label>
      <button onclick={test}>Test</button>
      <button class="primary" disabled={!link.name.trim() || !link.base_url.trim()} onclick={doLink}>Link</button>
    </div>
    {#if probe}<div class="small" style="margin-top: 0.4em" class:okc={probe.ok} class:badc={!probe.ok}>{probe.detail}{probe.models.length ? `: ${probe.models.slice(0, 8).map((m) => m.id).join(", ")}` : ""}</div>{/if}
  </div>

  <div class="section-title">Cloud APIs <span class="faint">· chat only, billed per token</span></div>
  {#each apis as f}
    <div class="card small">
      {#if f.providers.length}Keys found for: <b>{f.providers.join(", ")}</b>. {#if app.settings?.paid_policy === "block"}Blocked: Subscription-only is on in Settings.{:else}Chat asks before each paid use.{/if}
      {:else}No API keys set. That's fine: everything else works without them.{/if}
    </div>
  {/each}
</div>

{#if editing}
  <div class="modal-back" role="presentation" onclick={() => (editing = null)}>
    <div class="modal" style="width: 900px; height: 85vh" role="dialog" aria-label="Edit adapter" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (editing = null)}>
      <header><h2 class="grow">Edit adapter</h2><span class="small muted">saves to {editing.path}</span></header>
      <div class="body col" style="flex: 1"><textarea class="mono grow" spellcheck="false" bind:value={editing.text}></textarea>
        <div class="tiny muted">How to start the tool, its models and thinking levels, and how to tell if it would bill per token. See docs/adapters.md. Your copy overrides the built-in one with the same id.</div></div>
      <footer><button onclick={() => (editing = null)}>Cancel</button><button class="primary" onclick={saveEdit}>Save</button></footer>
    </div>
  </div>
{/if}

<style>
  .models { width: 100%; border-collapse: collapse; margin-top: 0.5em; }
  .models th { text-align: left; color: var(--muted); font-weight: 500; border-bottom: 1px solid var(--line); padding: 0.2em 0.5em 0.2em 0; }
  .models td { padding: 0.2em 0.5em 0.2em 0; border-bottom: 1px solid color-mix(in srgb, var(--line) 50%, transparent); }
  .okc { color: var(--c-green); }
  .badc { color: var(--c-red); }
  details summary { cursor: pointer; margin-top: 0.3em; }
</style>
