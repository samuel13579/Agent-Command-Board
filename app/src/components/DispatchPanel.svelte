<script module lang="ts">
  import type { ModelInfo as CachedModelInfo } from "../lib/api";
  // Persist fetched model lists across board/view switches within the same app session.
  const savedModels = new Map<string, CachedModelInfo[]>();
  const liveFetched = new Set<string>();
</script>

<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { dropFiles, pasteImages, screenshotFor, thumbOf, addPaths, referenceBlock, isImage, baseName } from "../lib/drop";
  import { api, errText, type DispatchRequest, type ModelInfo, type Note, type Skill, type TemplateInfo } from "../lib/api";
  import { app, ask, fail, refreshBoards, rememberDocs, saveSettings, toast, usableAgents } from "../lib/state.svelte";
  import { onAction } from "../lib/keys";
  import { loadSize, resizeHandle } from "../lib/resize";

  const TASK_KEY = "dispatchTask";
  const TASK_DEFAULT = 104;
  const TASK_MIN = 68;
  const TASK_MAX = 460;

  let { board, paused }: { board: string; paused: boolean } = $props();

  let taskHeight = $state(loadSize(TASK_KEY, TASK_DEFAULT, TASK_MIN, TASK_MAX));

  // Models per adapter, seeded from module-wide cache so switching boards keeps them.
  const cache: Record<string, ModelInfo[]> = $state(Object.fromEntries(savedModels));
  const loading: Record<string, boolean> = $state({});

  let task = $state("");
  let picked: Record<string, boolean> = $state({});
  // Files dropped on the task box: listed in the task as references the agents open themselves.
  let refs: string[] = $state([]);
  let model: Record<string, string> = $state({});
  let effort: Record<string, string> = $state({});
  let perm: Record<string, string> = $state({});
  // The head (★) plans and splits the task; no head = everyone gets the task.
  let head = $state(untrack(() => app.settings?.last_head ?? ""));
  let headWorks = $state(untrack(() => app.settings?.last_head_works ?? true));
  const mode = $derived<"each" | "head">(head ? "head" : "each");
  let restored = false;
  let template = $state("");
  let skills: string[] = $state([]);
  let notes: string[] = $state([]);
  let override = $state("");
  let preview: { agent: string; text: string; tokens: number }[] | null = $state(null);
  let previewTab = $state(0);
  let editing = $state(false);
  let busy = $state(false);
  let showExtras = $state(false);
  let allSkills: Skill[] = $state([]);
  let allNotes: Note[] = $state([]);
  let templates: TemplateInfo[] = $state([]);
  let taskEl: HTMLTextAreaElement | undefined = $state();

  const agents = $derived(usableAgents());
  const picks = $derived(agents.filter((a) => picked[a.adapter.id]).map((a) => a.adapter.id));

  async function loadModels(id: string, askTool = false) {
    if ((cache[id] && !askTool) || loading[id]) return;
    loading[id] = true;
    try {
      const list = await api.listModels(id, askTool);
      if (list.length || !cache[id]?.length) {
        cache[id] = list;
        if (list.length) savedModels.set(id, list);
      }
      if (askTool && list.length) {
        toast(`Updated ${list.length} models for ${ad(id)?.name ?? id}.`, "ok");
      }
    } catch (e) {
      cache[id] = cache[id] ?? [];
      if (askTool) toast(`Models for ${id}: ${errText(e)}`, "warn");
    } finally {
      loading[id] = false;
    }

    // For command-listed agents (like Antigravity), auto-refresh live models once per session in the background.
    if (!askTool && !liveFetched.has(id) && ad(id)?.models.command.length) {
      liveFetched.add(id);
      api.listModels(id, true)
        .then((live) => {
          if (live.length) {
            cache[id] = live;
            savedModels.set(id, live);
          }
        })
        .catch(() => {});
    }
  }

  $effect(() => {
    // Tick the agents picked last time (once the agent list is known).
    if (!restored && agents.length) {
      restored = true;
      untrack(() => {
        for (const id of app.settings?.last_picks ?? []) if (agents.some((a) => a.adapter.id === id)) picked[id] = true;
        if (head && !agents.some((a) => a.adapter.id === head)) head = "";
      });
    }
    for (const a of agents) {
      const id = a.adapter.id;
      if (perm[id] === undefined) perm[id] = app.settings?.last_permissions?.[id] ?? "";
      if (model[id] === undefined) model[id] = app.settings?.last_models?.[id] ?? app.settings?.agents.find((s) => s.adapter === id)?.model ?? "";
      if (effort[id] === undefined) effort[id] = app.settings?.last_efforts?.[id] ?? app.settings?.agents.find((s) => s.adapter === id)?.effort ?? "";
      loadModels(id);
    }
    if (agents.length === 1 && !Object.keys(picked).length) picked[agents[0].adapter.id] = true;
  });

  $effect(() => {
    if (app.prefillTask) { task = app.prefillTask; app.prefillTask = ""; taskEl?.focus(); }
  });

  // A board (often a sub-board) can name the agents to tick when you open it.
  let lastBoard = "";
  const boardCfg = $derived(app.boards.find((x) => x.name === board)?.config);
  $effect(() => {
    const b = board;
    if (b === lastBoard || !agents.length) return;
    lastBoard = b;
    untrack(() => {
      const want = (boardCfg?.agents ?? []).filter((id) => agents.some((a) => a.adapter.id === id));
      if (!want.length) return;
      for (const k of Object.keys(picked)) picked[k] = false;
      for (const id of want) picked[id] = true;
    });
  });

  // A head that gets unticked stops being the head.
  $effect(() => {
    if (head && !picked[head]) untrack(() => (head = ""));
  });

  // Remember who is ticked and who leads, so the next dispatch starts the same way.
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const snap = { last_picks: [...picks], last_head: head, last_head_works: headWorks };
    if (!restored) return;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      const s = app.settings;
      if (s && (JSON.stringify(s.last_picks) !== JSON.stringify(snap.last_picks) || s.last_head !== snap.last_head || s.last_head_works !== snap.last_head_works)) saveSettings(snap);
    }, 400);
  });

  function setHead(id: string) {
    if (head === id) { head = ""; return; }
    picked[id] = true;
    head = id;
  }

  function permissions(id: string) {
    const list = ad(id)?.launch.permissions ?? [];
    return list.filter((m) => m.level !== "unsafe" || app.settings?.allow_risky_permissions || perm[id] === m.id);
  }

  function efforts(id: string): string[] {
    const ad = app.adapters.find((a) => a.id === id);
    const m = cache[id]?.find((x) => x.id === model[id]);
    return m?.efforts?.length ? m.efforts : (m ? m.efforts : ad?.models.efforts ?? []);
  }

  function request(): DispatchRequest {
    let p = picks.map((id) => ({ adapter: id, model: model[id] ?? "", effort: effort[id] ?? "", permission: perm[id] ?? "" }));
    if (mode === "head" && head && !headWorks) p = p.filter((x) => x.adapter !== head);
    return { board, task: task.trim() + referenceBlock(refs), picks: p, template: mode === "head" ? "" : template, head: mode === "head" ? head : "", skills, notes, prompt_override: editing ? override : "", restart: [] };
  }

  async function doPreview() {
    try {
      preview = await api.previewPrompt(request());
      previewTab = 0;
      if (!editing) override = preview[0]?.text ?? "";
    } catch (e) { fail(e); }
  }

  async function send(confirmPaid = false) {
    if (!task.trim()) return toast("Type the task first.", "warn");
    if (!picks.length) return toast("Pick at least one agent.", "warn");
    if (mode === "head" && !head) return toast("Pick the head.", "warn");
    busy = true;
    try {
      if (mode === "head" && head && !headWorks) {
        // The head's model/thinking come from the last pick; save it so the core uses it.
        await saveSettings({ last_models: { ...app.settings!.last_models, [head]: model[head] ?? "" }, last_efforts: { ...app.settings!.last_efforts, [head]: effort[head] ?? "" }, last_permissions: { ...app.settings!.last_permissions, [head]: perm[head] ?? "" } });
      }
      const r = await api.dispatch(request(), confirmPaid);
      // The app saved the models it started with: take its copy so later saves don't undo that.
      app.settings = await api.getSettings();
      const started = r.outcomes.filter((o) => o.how === "launch" || o.how === "planning");
      const failed = r.outcomes.filter((o) => o.how === "failed");
      const onBoard = r.outcomes.filter((o) => o.how === "board");
      const parts = [`Task ${r.task_id} posted.`];
      if (started.length) parts.push(`Started ${started.map((o) => o.agent).join(", ")}${mode === "head" ? " (planning; workers start when it posts ready)" : ""}.`);
      if (onBoard.length) parts.push(`${onBoard.map((o) => o.agent).join(", ")} already listening.`);
      toast(parts.join(" "), "ok");
      for (const f of failed) toast(`${f.agent}: ${f.detail}`, "error");
      rememberDocs(refs);
      task = "";
      refs = [];
      preview = null;
      editing = false;
      override = "";
      await refreshBoards();
    } catch (e) {
      const msg = errText(e);
      if (msg.startsWith("PAID:")) {
        if (await ask(`${msg.slice(5)}\n\nThis may cost money per token. Start it anyway?`, { yes: "Start and pay", no: "No, don't start", danger: true })) return send(true);
      } else fail(e);
    } finally {
      busy = false;
    }
  }

  // Skills and notes load with the panel (not only when opened) so last time's ticks and the recent list are ready.
  let libBoard = "";
  async function loadLib() {
    const b = board;
    try {
      const [sk, nt] = await Promise.all([api.listSkills(), api.listNotes(b)]);
      if (b !== board) return;
      allSkills = sk;
      allNotes = nt;
      libBoard = b;
      // Tick again what was ticked last time on this board (only what still exists).
      skills = (app.settings?.last_skills?.[b] ?? []).filter((n) => sk.some((s) => s.name === n));
      notes = (app.settings?.last_notes?.[b] ?? []).filter((n) => nt.some((x) => x.path === n));
    } catch (e) { fail(e); }
  }

  $effect(() => {
    void board;
    untrack(loadLib);
  });

  // Remember the ticks per board.
  let tickTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const snapS = [...skills], snapN = [...notes], b = board;
    if (libBoard !== b) return;
    clearTimeout(tickTimer);
    tickTimer = setTimeout(() => {
      const s = app.settings;
      if (!s) return;
      if (JSON.stringify(s.last_skills?.[b] ?? []) === JSON.stringify(snapS) && JSON.stringify(s.last_notes?.[b] ?? []) === JSON.stringify(snapN)) return;
      saveSettings({ last_skills: { ...s.last_skills, [b]: snapS }, last_notes: { ...s.last_notes, [b]: snapN } });
    }, 400);
  });

  async function loadExtras() {
    showExtras = !showExtras;
    if (showExtras) {
      templates = (await api.listTemplates(board)).templates.filter((t) => !["head", "worker", "chat"].includes(t.name));
    }
  }

  // Recent documents: files used or opened lately, plus this board's newest notes.
  const recentFiles = $derived((app.settings?.recent_docs ?? []).filter((p) => !refs.includes(p)).slice(0, 8));
  const recentNotes = $derived(
    [...allNotes].filter((n) => n.scope !== "library" && !refs.includes(n.path)).sort((a, b) => b.modified - a.modified).slice(0, 5),
  );

  // Make the ticked skills and notes part of every task sent to this board.
  async function pinToBoard() {
    const cfg = boardCfg;
    if (!cfg) return;
    const merged = { ...$state.snapshot(cfg), skills: [...new Set([...cfg.skills, ...skills])], notes: [...new Set([...cfg.notes, ...notes])] };
    try {
      await api.saveBoardConfig(board, merged);
      await refreshBoards();
      toast(`${board} now adds ${merged.skills.length} skill${merged.skills.length === 1 ? "" : "s"} and ${merged.notes.length} note${merged.notes.length === 1 ? "" : "s"} to every task.`, "ok");
    } catch (e) { fail(e); }
  }

  // A quick note (for example an improvement idea) saved to the library and ticked for this task.
  let noteName = $state("");
  let noteText = $state("");
  let noteOpen = $state(false);
  async function addNote() {
    if (!noteName.trim() || !noteText.trim()) return toast("Give the note a name and some text.", "warn");
    try {
      const path = await api.saveNote(noteName.trim(), noteText);
      allNotes = await api.listNotes(board);
      if (!notes.includes(path)) notes = [...notes, path];
      noteName = ""; noteText = ""; noteOpen = false;
      toast("Note saved in your library and attached to this task.", "ok");
    } catch (e) { fail(e); }
  }

  onMount(() => onAction("dispatch.focus", () => taskEl?.focus()));

  const ad = (id: string) => app.adapters.find((a) => a.id === id);
  const costNote = (id: string) => ({ subscription: "plan", api: "pay per token", local: "local", mixed: "depends", free: "free" })[ad(id)?.cost ?? "mixed"];
</script>

<div class="card dispatch">
  <div class="row"><h2 class="grow">Dispatch a task</h2>{#if paused}<span class="chip warn">paused</span>{/if}</div>
  <div class="task-box" use:dropFiles={(paths) => (refs = addPaths(refs, paths))} use:pasteImages={(paths) => (refs = addPaths(refs, paths))}>
    <textarea class="task-input" bind:this={taskEl} style:height="{taskHeight}px" bind:value={task} placeholder="What should the agents do? e.g. “Add a dark mode toggle to the settings page and test it.”"
      onkeydown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); send(); } }}></textarea>
    {#if refs.length}
      <div class="refs row wrap">
        {#each refs as r (r)}<span class="chip small ref" title={r}>{#if thumbOf(r)}<img class="thumb" src={thumbOf(r)} alt="" />{:else}{isImage(r) ? "🖼" : "📄"}{/if} {baseName(r)}<button class="ghost tiny" aria-label="Remove {baseName(r)}" onclick={() => (refs = refs.filter((x) => x !== r))}>✕</button></span>{/each}
      </div>
    {/if}
    <div class="row drophint">
      <span class="tiny faint grow">Paste a screenshot or copied image, or drop files here, to give the agents references.</span>
      <button class="outline small" title="Select an area of the screen, then paste it here" onclick={() => screenshotFor(taskEl)}>📷 Screenshot</button>
    </div>
    {#if recentFiles.length || recentNotes.length}
      <select class="recent small" aria-label="Add a recent document" value="" onchange={(e) => { const el = e.target as HTMLSelectElement; if (el.value) refs = addPaths(refs, [el.value]); el.value = ""; }}>
        <option value="">＋ Recent documents…</option>
        {#if recentFiles.length}<optgroup label="Recently used or opened">{#each recentFiles as p (p)}<option value={p} title={p}>{baseName(p)}</option>{/each}</optgroup>{/if}
        {#if recentNotes.length}<optgroup label="Newest notes on this board">{#each recentNotes as n (n.path)}<option value={n.path} title={n.path}>{n.title || n.name}</option>{/each}</optgroup>{/if}
      </select>
    {/if}
    <div
      class="resize-handle row subtle"
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize task box"
      aria-valuemin={TASK_MIN}
      aria-valuemax={TASK_MAX}
      aria-valuenow={taskHeight}
      title="Drag to resize task box · Double-click to reset"
      use:resizeHandle={{
        key: TASK_KEY,
        axis: "y",
        dir: 1,
        get: () => taskHeight,
        set: (v) => (taskHeight = v),
        fallback: TASK_DEFAULT,
        min: TASK_MIN,
        max: TASK_MAX,
      }}
    ></div>
  </div>

  <div class="section-title">Agents</div>
  {#each agents as { adapter: a } (a.id)}
    <div class="pick" class:on={picked[a.id]}>
      <div class="row">
        <label class="row grow minw0">
          <input type="checkbox" bind:checked={picked[a.id]} />
          <b class="ellipsis">{a.name}</b>
          <span class="cost-tag" class:paid={a.cost === "api"}>{costNote(a.id)}</span>
          {#if !a.verified}<span class="unverified-tag" title="Launch flags not yet verified">unverified</span>{/if}
        </label>
        {#if agents.length > 1}
          <button class="headbtn small" class:on={head === a.id} onclick={() => setHead(a.id)}
            title={head === a.id ? "Head: plans the task and splits it between the others. Click to remove." : "Make this agent the head: it plans and gives each of the others a part"}>★ {head === a.id ? "Head" : "Head"}</button>
        {/if}
      </div>
      {#if picked[a.id]}
        <div class="row opts">
          {#if cache[a.id]?.length}
            <select bind:value={model[a.id]} title="Model">
              <option value="">default model</option>
              {#if model[a.id] && !cache[a.id].some((m) => m.id === model[a.id])}
                <option value={model[a.id]}>{model[a.id]}</option>
              {/if}
              {#each cache[a.id] as m}<option value={m.id}>{m.label || m.id}</option>{/each}
            </select>
          {:else}
            <input bind:value={model[a.id]} placeholder={a.models.free_text_hint || "model (empty = default)"} title="Model" />
          {/if}
          {#if efforts(a.id).length}
            <select bind:value={effort[a.id]} title="Thinking level">
              <option value="">default thinking</option>
              {#each efforts(a.id) as e}<option value={e}>{e}</option>{/each}
            </select>
          {/if}
          {#if permissions(a.id).length}
            <select bind:value={perm[a.id]} title="Permissions: what the agent may do without asking you">
              {#each permissions(a.id) as m}<option value={m.id === "default" ? "" : m.id}>{m.level === "unsafe" ? "⚠ " : ""}{m.label}</option>{/each}
            </select>
          {/if}
          {#if a.models.command.length}<button class="outline small" title="Ask the tool for its model list (may start it briefly)" disabled={loading[a.id]} onclick={() => loadModels(a.id, true)}>{loading[a.id] ? "…" : "↻"}</button>{/if}
        </div>
      {/if}
    </div>
  {:else}
    <div class="muted small">No coding agents found on this computer. See <a href="#models" onclick={() => (app.view = "models")}>Models & agents</a> to install or link one. To just talk to a local model, use <a href="#chat" onclick={() => (app.view = "chat")}>Chat</a>.</div>
  {/each}

  {#if head}
    <div class="small modeline">
      <b>★ {ad(head)?.name ?? head}</b> plans and splits the task{picks.length > 1 ? `; ${picks.filter((p) => p !== head).map((p) => ad(p)?.name ?? p).join(", ")} start when it assigns their parts` : ""}.
      <label class="row"><input type="checkbox" bind:checked={headWorks} /> the head also takes a part</label>
    </div>
  {:else if picks.length > 1}
    <div class="tiny muted modeline">Everyone gets the task and splits it on the board. Click ★ on an agent to make it the head instead.</div>
  {/if}

  {#if boardCfg?.skills.length || boardCfg?.notes.length}
    <div class="tiny muted boardadds">This board adds {[boardCfg.skills.length ? `skills: ${boardCfg.skills.join(", ")}` : "", boardCfg.notes.length ? `${boardCfg.notes.length} note${boardCfg.notes.length > 1 ? "s" : ""}` : ""].filter(Boolean).join(" and ")} to every task.</div>
  {/if}
  <button class="outline small more" onclick={loadExtras}>{showExtras ? "▾" : "▸"} Skills, notes, template{skills.length + notes.length ? ` (${skills.length + notes.length} attached)` : ""}</button>
  {#if showExtras}
    <div class="extras">
      {#if mode === "each"}
        <label class="field"><span class="small">Prompt template</span>
          <select bind:value={template}><option value="">automatic ({picks.length === 1 ? "solo" : app.settings?.template || "team"})</option>{#each templates as t}<option value={t.name}>{t.name}: {t.description}</option>{/each}</select>
        </label>
      {/if}
      <div class="small"><b>Skills</b> <span class="muted">(each agent is told where to find them)</span></div>
      <div class="checks">{#each allSkills as s}<label class="small" title={s.description}><input type="checkbox" value={s.name} bind:group={skills} /> {s.name}{app.settings?.default_skills.includes(s.name) ? " (always)" : ""}</label>{:else}<span class="muted small">No skills yet: see Library.</span>{/each}</div>
      <div class="small"><b>Notes</b> <span class="muted">(files the agents should read)</span></div>
      <div class="checks">{#each allNotes as n}<label class="small" title={n.path}><input type="checkbox" value={n.path} bind:group={notes} /> {n.title || n.name} <span class="muted">{n.scope}</span></label>{:else}<span class="muted small">No notes yet.</span>{/each}</div>
      <div class="tiny muted">The ticks are remembered for {board}.</div>
      <div class="row wrap" style="margin-top: 0.3em">
        <button class="outline small" disabled={!skills.length && !notes.length} title="Every task sent to this board will get the ticked skills and notes" onclick={pinToBoard}>Use ticked ones on every task here</button>
        <button class="outline small" onclick={() => (noteOpen = !noteOpen)}>＋ New note</button>
        <button class="outline small" onclick={() => (app.view = "library")}>＋ New skill (Library)</button>
      </div>
      {#if noteOpen}
        <div class="col" style="margin-top: 0.3em; gap: 0.3em">
          <input bind:value={noteName} placeholder="Note name, e.g. improvements" />
          <textarea bind:value={noteText} rows="3" placeholder="What the agents should know or improve…"></textarea>
          <div class="row"><button class="primary small" onclick={addNote}>Save and attach</button></div>
        </div>
      {/if}
    </div>
  {/if}

  <div class="row actions">
    <button class="outline" onclick={doPreview} disabled={!picks.length}>Preview prompt</button>
    <button class="primary grow" disabled={busy || !task.trim() || !picks.length} onclick={() => send()}>{busy ? "Starting…" : `Dispatch${picks.length ? ` to ${picks.length}` : ""}`}</button>
  </div>
  <div class="tiny muted">Ctrl+Enter sends. Agents open in terminal tabs below{app.settings?.terminal === "external" ? " (set to your OS terminal in Settings)" : ""}.</div>
</div>

{#if preview}
  <div class="modal-back" role="presentation" onclick={() => (preview = null)}>
    <div class="modal" style="width: 900px; height: 80vh" role="dialog" aria-label="Prompt preview" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (preview = null)}>
      <header>
        <h2 class="grow">What each agent gets</h2>
        {#each preview as p, i}<button class:primary={previewTab === i} onclick={() => (previewTab = i)}>{p.agent} · ~{p.tokens} tokens</button>{/each}
      </header>
      <div class="body col" style="flex: 1">
        {#if editing}
          <textarea class="mono grow" style="min-height: 50vh" bind:value={override}></textarea>
          <div class="tiny muted">Your edited text goes to every agent in this dispatch, as is. Change templates for good in Prompts.</div>
        {:else}
          <pre class="mono grow previewtext">{preview[previewTab]?.text}</pre>
        {/if}
      </div>
      <footer>
        <span class="tiny muted grow">Built from the template, your rules (Prompts), and the skills and notes you attached. The task id is filled in when it is posted.</span>
        {#if editing}<button class="outline" onclick={() => { editing = false; override = ""; }}>Discard my edits</button>{:else}<button class="outline" onclick={() => { editing = true; override = preview?.[previewTab]?.text ?? ""; }}>Edit for this dispatch</button>{/if}
        <button class="outline" onclick={() => (preview = null)}>Close</button>
        <button class="primary" onclick={() => { preview = null; send(); }}>Dispatch</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .task-box { display: flex; flex-direction: column; margin-top: 0.2em; }
  .task-box :global(.drop-over), .task-box:global(.drop-over) { outline: 2px dashed var(--c-blue); outline-offset: 2px; border-radius: var(--radius-sm); }
  .refs { gap: 0.3em; margin-top: 0.3em; flex-wrap: wrap; }
  .ref { display: inline-flex; align-items: center; gap: 0.25em; max-width: 260px; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .ref button { padding: 0 0.2em; min-height: 0; }
  .thumb { height: 2.2em; max-width: 5em; object-fit: cover; border-radius: 3px; }
  .drophint { margin-top: 0.2em; }
  .recent { margin-top: 0.3em; max-width: 100%; }
  .dispatch .task-input { resize: none; min-height: 68px; margin-top: 0; }
  .minw0 { min-width: 0; }
  .pick {
    padding: 0.45em 0.55em;
    border-radius: var(--radius-sm);
    border: 1px solid var(--line);
    background: var(--bg2);
    margin-bottom: 0.35em;
    transition: border-color 140ms ease, background-color 140ms ease;
  }
  .pick:hover { border-color: var(--line-strong); }
  .pick.on {
    border-color: color-mix(in srgb, var(--accent) 55%, var(--line));
    background: var(--panel2);
  }
  .cost-tag {
    font-size: 0.78em;
    font-weight: 500;
    padding: 0.06em 0.5em;
    border-radius: 999px;
    border: 1px solid var(--line-strong);
    background: var(--panel);
    color: var(--muted);
    white-space: nowrap;
  }
  .cost-tag.paid {
    background: var(--attn-bg);
    border-color: color-mix(in srgb, var(--c-yellow) 60%, var(--line));
    color: var(--c-yellow);
  }
  .unverified-tag {
    font-size: 0.75em;
    padding: 0.04em 0.45em;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--c-yellow) 55%, var(--line));
    background: var(--attn-bg);
    color: var(--c-yellow);
    white-space: nowrap;
  }
  .opts { margin: 0.35em 0 0.1em 1.55em; flex-wrap: wrap; }
  .opts select, .opts input { flex: 1 1 120px; min-width: 0; max-width: 240px; }
  .opts select[title^="Permissions"] { max-width: 100%; }
  .modeline { margin-top: 0.45em; padding: 0.45em 0.6em; border-radius: var(--radius-sm); background: var(--panel2); border: 1px solid var(--line); }
  .headbtn {
    background: var(--panel);
    border: 1px solid var(--line-strong);
    color: var(--muted);
    padding: 0.14em 0.6em;
    border-radius: 999px;
    font-weight: 600;
  }
  .headbtn:hover, .headbtn:focus-visible {
    border-color: var(--c-yellow);
    color: var(--text);
    background: var(--panel3);
  }
  .headbtn.on {
    color: var(--badge-text);
    background: var(--c-yellow-fill);
    border-color: var(--c-yellow-fill);
    font-weight: 700;
  }
  .more { margin-top: 0.5em; }
  .boardadds { margin-top: 0.5em; }
  .extras { margin-top: 0.4em; padding: 0.4em 0 0.35em 0.7em; border-left: 2px solid var(--line-strong); }
  .checks { display: flex; flex-direction: column; gap: 0.15em; margin: 0.2em 0 0.6em; max-height: 160px; overflow: auto; }
  .actions { margin: 0.7em 0 0.35em; flex-wrap: wrap; }
  .previewtext { background: var(--bg2); border: 1px solid var(--line); border-radius: var(--radius-sm); padding: 0.8em; margin: 0; overflow: auto; }
</style>
