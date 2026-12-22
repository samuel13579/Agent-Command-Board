<script lang="ts">
  import { onMount } from "svelte";
  import { open } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, type Note, type Skill } from "../lib/api";
  import { ask, app, fail, openPreview, saveSettings, toast } from "../lib/state.svelte";

  let tab = $state<"skills" | "notes">("skills");
  let skills: Skill[] = $state([]);
  let notes: Note[] = $state([]);
  let sel = $state("");
  let name = $state("");
  let description = $state("");
  let body = $state("");
  let isNew = $state(false);
  let noteName = $state("");
  let noteText = $state("");

  const withSkillsDir = $derived(app.adapters.filter((a) => a.kind === "cli" && a.skills.dir && !a.extends && app.found.some((f) => f.id === a.id && f.state === "ready")));

  async function load() {
    try { [skills, notes] = await Promise.all([api.listSkills(), api.listNotes(app.board || undefined)]); } catch (e) { fail(e); }
  }
  onMount(load);

  async function pick(s: Skill) {
    try { const [d, b] = await api.readSkill(s.name); sel = s.name; name = s.name; description = d; body = b; isNew = false; } catch (e) { fail(e); }
  }
  function newSkill() { sel = ""; name = ""; description = ""; body = "# What to do\n\n1. \n2. \n"; isNew = true; }
  async function save() {
    try { await api.saveSkill(name, description, body); toast(`Saved skill ${name}.`, "ok"); sel = name; isNew = false; await load(); } catch (e) { fail(e); }
  }
  async function del() {
    if (!(await ask(`Delete skill ${sel}? It is also removed from the agents it was installed into.`, { yes: "Delete", no: "Keep", danger: true }))) return;
    try { await api.deleteSkill(sel); sel = ""; isNew = false; await load(); } catch (e) { fail(e); }
  }
  async function importOne() {
    const d = await open({ directory: true, title: "Folder with a SKILL.md" });
    if (typeof d !== "string") return;
    try { const n = await api.importSkill(d); toast(`Imported ${n}.`, "ok"); await load(); } catch (e) { fail(e); }
  }
  async function install(s: Skill, adapter: string, on: boolean) {
    try { await api.installSkill(s.name, adapter, on); await load(); } catch (e) { fail(e); }
  }
  async function toggleDefault(n: string, on: boolean) {
    const list = new Set(app.settings?.default_skills ?? []);
    if (on) list.add(n); else list.delete(n);
    await saveSettings({ default_skills: [...list] });
  }
  async function saveNote() {
    try { const p = await api.saveNote(noteName, noteText); toast(`Saved ${p}`, "ok"); noteName = ""; noteText = ""; await load(); } catch (e) { fail(e); }
  }
  async function delNote(n: Note) {
    if (!(await ask(`Delete note ${n.name}?`, { yes: "Delete", no: "Keep", danger: true }))) return;
    try { await api.deleteNote(n.path); await load(); } catch (e) { fail(e); }
  }
  const current = $derived(skills.find((s) => s.name === sel));
</script>

<div class="page">
  <div class="row"><h1 class="grow">Library</h1>
    <button class:primary={tab === "skills"} onclick={() => (tab = "skills")}>Skills</button>
    <button class:primary={tab === "notes"} onclick={() => (tab = "notes")}>Notes</button></div>
  {#if tab === "skills"}
    <p class="lead">Skills are short how-to files (the open SKILL.md format) any agent can follow. Attach them to a dispatch, attach some to every dispatch, or install them into an agent's own skills folder so it always has them.</p>
    <div class="split">
      <div class="col">
        <div class="row"><button class="primary" onclick={newSkill}>+ New skill</button><button onclick={importOne}>Import folder…</button></div>
        {#each skills as s (s.name)}
          <div class="list-item" class:active={s.name === sel} role="button" tabindex="0" onclick={() => pick(s)} onkeydown={(e) => e.key === "Enter" && pick(s)}>
            <div class="row"><b class="grow ellipsis">{s.name}</b><span class="tiny faint">~{s.tokens} tok</span></div>
            <div class="small muted ellipsis">{s.description}</div>
            {#if s.installed.length || app.settings?.default_skills.includes(s.name)}<div class="tiny faint">{app.settings?.default_skills.includes(s.name) ? "every dispatch · " : ""}{s.installed.length ? `in ${s.installed.join(", ")}'s skills folder` : ""}</div>{/if}
          </div>
        {/each}
      </div>
      <div class="col">
        {#if sel || isNew}
          <label class="field"><span>Name</span><input bind:value={name} disabled={!isNew} placeholder="lower-case-with-dashes" /></label>
          <label class="field"><span>When to use it</span><input bind:value={description} placeholder="Use when … (agents read this to decide)" /><span class="hint">The description is what agents see first: say when the skill applies.</span></label>
          <label class="field grow"><span>Steps</span><textarea class="mono" rows="16" bind:value={body}></textarea></label>
          <div class="row"><button class="primary" disabled={!name.trim() || !description.trim()} onclick={save}>Save</button>
            {#if current}<button onclick={() => revealItemInDir(current.file)}>Show file</button><button class="danger" onclick={del}>Delete</button>{/if}</div>
          {#if current}
            <div class="section-title">Use it</div>
            <label class="small"><input type="checkbox" checked={app.settings?.default_skills.includes(current.name)} onchange={(e) => toggleDefault(current.name, (e.target as HTMLInputElement).checked)} /> attach to every dispatch</label>
            {#each withSkillsDir as a}
              <label class="small"><input type="checkbox" checked={current.installed.includes(a.id)} onchange={(e) => install(current, a.id, (e.target as HTMLInputElement).checked)} /> install into {a.name} <span class="faint">({a.skills.dir})</span></label>
            {/each}
          {/if}
        {:else}<div class="empty">Pick a skill, or make a new one.</div>{/if}
      </div>
    </div>
  {:else}
    <p class="lead">Notes are documents you want agents to read: specs, style guides, decisions. Library notes work on every board; each board also has its own notes folder that agents write to.</p>
    <div class="split">
      <div class="col">
        {#each notes as n (n.path)}
          <div class="list-item row">
            <div class="grow" role="button" tabindex="0" onclick={() => openPreview(n.path)} onkeydown={(e) => e.key === "Enter" && openPreview(n.path)}>
              <div class="ellipsis"><b>{n.title || n.name}</b></div><div class="tiny faint">{n.scope} · ~{n.tokens} tok</div></div>
            {#if n.scope === "library"}<button class="ghost small" aria-label="Delete" onclick={() => delNote(n)}>✕</button>{/if}
          </div>
        {:else}<div class="muted small">No notes yet.</div>{/each}
      </div>
      <div class="col">
        <h2>New library note</h2>
        <input bind:value={noteName} placeholder="file name (e.g. style-guide)" />
        <textarea class="mono" rows="18" bind:value={noteText} placeholder="# Title&#10;&#10;Markdown text the agents should read."></textarea>
        <div class="row"><button class="primary" disabled={!noteName.trim() || !noteText.trim()} onclick={saveNote}>Save note</button></div>
      </div>
    </div>
  {/if}
</div>

<style>
  .split { height: auto; }
</style>
