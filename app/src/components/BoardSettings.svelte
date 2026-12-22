<script lang="ts">
  // Board settings (board.toml), or a new sub-board under this board.
  import { onMount, untrack } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { api, type BoardConfig, type BoardSummary, type Note, type Skill, type TemplateInfo } from "../lib/api";
  import { app, fail, refreshBoards, toast, usableAgents } from "../lib/state.svelte";

  let { board, mode, onclose }: { board: BoardSummary; mode: "edit" | "sub"; onclose: () => void } = $props();

  // The dialog edits a copy taken when it opens.
  const sub = untrack(() => mode === "sub");
  const start = untrack(() => $state.snapshot(board));
  let name = $state("");
  let project = $state("");
  let cfg: BoardConfig = $state(sub ? { parent: start.name, description: "", skills: [], notes: [], agents: [], template: "" } : start.config);
  let skills: Skill[] = $state([]);
  let notes: Note[] = $state([]);
  let templates: TemplateInfo[] = $state([]);
  let busy = $state(false);
  const agents = usableAgents();

  onMount(async () => {
    try {
      [skills, notes] = await Promise.all([api.listSkills(), api.listNotes(board.name)]);
      templates = (await api.listTemplates(board.name)).templates.filter((t) => !["head", "worker", "chat"].includes(t.name));
    } catch (e) { fail(e); }
  });

  async function pickProject() {
    const d = await open({ directory: true, title: "Folder the sub-board works in", defaultPath: board.project || undefined });
    if (typeof d === "string") project = d;
  }

  async function save() {
    busy = true;
    try {
      if (sub) {
        const b = await api.newSubBoard(board.name, name.trim(), project, $state.snapshot(cfg));
        await refreshBoards();
        app.board = b;
        toast(`Sub-board ${b} ready: every task sent there gets its skills.`, "ok");
      } else {
        await api.saveBoardConfig(board.name, $state.snapshot(cfg));
        await refreshBoards();
        toast("Board settings saved.", "ok");
      }
      onclose();
    } catch (e) { fail(e); } finally { busy = false; }
  }
</script>

<div class="modal-back" role="presentation" onclick={onclose}>
  <div class="modal" style="width: 720px" role="dialog" aria-label="Board settings" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && onclose()}>
    <header><h2 class="grow">{sub ? `New sub-board under ${board.name}` : `${board.name} settings`}</h2></header>
    <div class="body col">
      {#if sub}
        <p class="small muted">A sub-board is a board for one kind of work inside this project (art, tests, docs, research…). It has its own log and brings its own skills, notes and agents to every task you send there. It shows under {board.name} in the sidebar.</p>
        <label class="field"><span>Name</span><input bind:value={name} placeholder="e.g. Art" /><span class="hint">The board is called {board.name}-{name.trim() || "Name"}.</span></label>
        <label class="field"><span>Works in</span><div class="row"><input class="grow" bind:value={project} placeholder={board.project || "project folder"} /><button onclick={pickProject}>Browse…</button></div><span class="hint">Empty = the same project as {board.name}.</span></label>
      {:else if cfg.parent}
        <p class="small muted">Sub-board of <b>{cfg.parent}</b>.</p>
      {/if}
      <label class="field"><span>What it is for</span><input bind:value={cfg.description} placeholder="e.g. car models and textures in Blender" /></label>

      <div class="grid">
        <div>
          <div class="small"><b>Skills for every task here</b></div>
          <div class="checks">
            {#each skills as s}<label class="small" title={s.description}><input type="checkbox" value={s.name} bind:group={cfg.skills} /> {s.name}</label>
            {:else}<span class="muted small">No skills yet.</span>{/each}
          </div>
          <button class="ghost small" onclick={() => { onclose(); app.view = "library"; }}>+ Make a new skill in Library</button>
        </div>
        <div>
          <div class="small"><b>Notes for every task here</b></div>
          <div class="checks">
            {#each notes as n}<label class="small" title={n.path}><input type="checkbox" value={n.path} bind:group={cfg.notes} /> {n.title || n.name} <span class="faint">{n.scope}</span></label>
            {:else}<span class="muted small">No notes yet.</span>{/each}
          </div>
        </div>
        <div>
          <div class="small"><b>Agents ticked when you open it</b></div>
          <div class="checks">
            {#each agents as { adapter: a }}<label class="small"><input type="checkbox" value={a.id} bind:group={cfg.agents} /> {a.name}</label>{/each}
          </div>
        </div>
        <div>
          <label class="field"><span class="small"><b>Prompt template</b></span>
            <select bind:value={cfg.template}><option value="">app default</option>{#each templates as t}<option value={t.name}>{t.name}: {t.description}</option>{/each}</select></label>
        </div>
      </div>
    </div>
    <footer>
      <button onclick={onclose}>Cancel</button>
      <button class="primary" disabled={busy || (sub && !name.trim())} onclick={save}>{sub ? "Create sub-board" : "Save"}</button>
    </footer>
  </div>
</div>

<style>
  .grid { display: grid; grid-template-columns: 1fr 1fr; gap: 0.8em 1.2em; margin-top: 0.6em; }
  .checks { display: flex; flex-direction: column; gap: 0.1em; margin: 0.3em 0; max-height: 170px; overflow: auto; }
</style>
