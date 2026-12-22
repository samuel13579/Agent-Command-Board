<script lang="ts">
  import { onMount } from "svelte";
  import { api, type Rule, type TemplateInfo } from "../lib/api";
  import { ask, app, fail, saveSettings, toast } from "../lib/state.svelte";

  let templates: TemplateInfo[] = $state([]);
  let rules: Rule[] = $state([]);
  let variables: [string, string][] = $state([]);
  let sel = $state("team");
  let scopeBoard = $state("");
  let scopeAgent = $state("");
  let info: TemplateInfo | null = $state(null);
  let text = $state("");
  let rendered = $state("");
  let tokens = $state(0);
  let editor: HTMLTextAreaElement | undefined = $state();
  let ruleEdit: Rule | null = $state(null);

  async function loadList() {
    try { const l = await api.listTemplates(scopeBoard || undefined); templates = l.templates; rules = l.rules; variables = l.variables; } catch (e) { fail(e); }
  }
  async function loadOne() {
    try { info = await api.getTemplate(sel, scopeBoard || undefined, scopeAgent || undefined); text = info.text; } catch (e) { fail(e); }
  }
  onMount(async () => { await loadList(); await loadOne(); });

  $effect(() => { void sel; void scopeBoard; void scopeAgent; loadOne(); });

  // Live preview with example values.
  $effect(() => {
    const on = new Set(app.settings?.rules ?? []);
    const sample: Record<string, string> = {
      task: "Add a dark mode toggle to the settings page.", task_id: "1218.5", agent: scopeAgent || "claude", agent_name: "Claude Code", user: app.settings?.user_name || "you",
      board: scopeBoard || "MyProject", board_dir: "~/ai-boards/MyProject", board_cmd: "~/ai-boards/MyProject/bb", project: "~/code/my-project", team: "claude, codex",
      head: sel === "head" || sel === "worker" ? "claude" : "", workers: sel === "head" || sel === "worker" ? "claude, codex" : "", head_works: "yes", assign_id: sel === "worker" ? "1218.9" : "",
      categories: "ui backend tests docs research review", protocol: "~/ai-boards/PROTOCOL.md", date: new Date().toISOString().slice(0, 10), skills: "", notes: "",
      rules: rules.filter((r) => on.has(r.id)).map((r) => `- ${r.text}`).join("\n"),
    };
    const t = text;
    const h = setTimeout(() => api.renderTemplate(t, sample).then(([r, n]) => { rendered = r; tokens = n; }).catch(() => {}), 200);
    return () => clearTimeout(h);
  });

  async function save() {
    try { const f = await api.saveTemplate(sel, text, scopeBoard || undefined, scopeAgent || undefined); toast(`Saved ${f}`, "ok"); await loadList(); await loadOne(); } catch (e) { fail(e); }
  }
  async function reset() {
    if (!(await ask("Remove your copy at this scope and go back to the one underneath it?", { yes: "Remove my copy", no: "Keep it" }))) return;
    try { await api.resetTemplate(sel, scopeBoard || undefined, scopeAgent || undefined); await loadList(); await loadOne(); } catch (e) { fail(e); }
  }
  function insert(v: string) {
    if (!editor) return;
    const s = editor.selectionStart, e = editor.selectionEnd;
    text = text.slice(0, s) + `{{${v}}}` + text.slice(e);
    requestAnimationFrame(() => { editor!.focus(); editor!.selectionStart = editor!.selectionEnd = s + v.length + 4; });
  }
  async function toggleRule(id: string, on: boolean) {
    const s = new Set(app.settings?.rules ?? []);
    if (on) s.add(id); else s.delete(id);
    await saveSettings({ rules: [...s] });
  }
  async function saveRule() {
    if (!ruleEdit) return;
    try { await api.saveRule(ruleEdit); ruleEdit = null; await loadList(); } catch (e) { fail(e); }
  }
  const agentChoices = $derived(app.adapters.filter((a) => a.kind === "cli"));
</script>

<div class="page">
  <h1>Prompts</h1>
  <p class="lead">Every dispatch sends each agent a prompt built from a template plus your task. Change the wording here: for everyone, for one board, or for one agent. Turn rules on or off to add standing instructions to every prompt.</p>

  <div class="layout">
    <div class="col">
      <div class="section-title">Templates</div>
      {#each templates as t (t.name)}
        <div class="list-item" class:active={t.name === sel} role="button" tabindex="0" onclick={() => (sel = t.name)} onkeydown={(e) => e.key === "Enter" && (sel = t.name)}>
          <div class="row"><b class="grow">{t.name}</b>{#if t.customized}<span class="chip tiny">yours</span>{/if}{#if app.settings?.template === t.name}<span class="chip ok tiny">default</span>{/if}</div>
          <div class="small muted">{t.description}</div>
        </div>
      {/each}
      <label class="field" style="margin-top: 0.8em"><span class="small">Default for dispatches</span>
        <select value={app.settings?.template} onchange={(e) => saveSettings({ template: (e.target as HTMLSelectElement).value })}>
          {#each templates.filter((t) => !["head", "worker", "chat", "plan"].includes(t.name)) as t}<option value={t.name}>{t.name}</option>{/each}
        </select><span class="hint">One agent picked uses “solo” when this is “team”.</span></label>

      <div class="section-title">Rules <span class="faint">→ {"{{rules}}"}</span></div>
      {#each rules as r (r.id)}
        <div class="rule">
          <label class="row small"><input type="checkbox" checked={app.settings?.rules.includes(r.id)} onchange={(e) => toggleRule(r.id, (e.target as HTMLInputElement).checked)} /><b class="grow">{r.label}</b>
            <button class="ghost small" onclick={() => (ruleEdit = { ...r })}>edit</button></label>
          <div class="tiny muted">{r.text}</div>
        </div>
      {/each}
      <button class="small" onclick={() => (ruleEdit = { id: "", label: "", text: "", default_on: false })}>+ Add a rule</button>
    </div>

    <div class="col editor">
      <div class="row wrap">
        <b>{sel}</b>
        <select bind:value={scopeBoard} onchange={loadList} title="Where this copy applies"><option value="">for every board</option>{#each app.boards as b}<option value={b.name}>only board {b.name}</option>{/each}</select>
        <select bind:value={scopeAgent} title="Which agent"><option value="">for every agent</option>{#each agentChoices as a}<option value={a.id}>only {a.name}</option>{/each}</select>
        <span class="tiny faint grow ellipsis" title={info?.source}>using: {info?.source}</span>
        <button onclick={reset}>Reset</button>
        <button class="primary" disabled={text === info?.text} onclick={save}>Save</button>
      </div>
      <textarea class="mono" bind:this={editor} bind:value={text} spellcheck="false"></textarea>
      <div class="vars small">
        {#each variables as [v, d]}<button class="chip" title={d} onclick={() => insert(v)}>{`{{${v}}}`}</button>{/each}
        <span class="tiny muted">Blocks: <code>{"{{#if head}}…{{else}}…{{/if}}"}</code>, <code>{"{{#unless x}}…{{/unless}}"}</code></span>
      </div>
      <div class="section-title row">Preview with example values <span class="right">~{tokens} tokens</span></div>
      <pre class="mono out">{rendered}</pre>
    </div>
  </div>
</div>

{#if ruleEdit}
  <div class="modal-back" role="presentation" onclick={() => (ruleEdit = null)}>
    <div class="modal" style="width: 640px" role="dialog" aria-label="Rule" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (ruleEdit = null)}>
      <header><h2>Rule</h2></header>
      <div class="body">
        <label class="field"><span>Id</span><input bind:value={ruleEdit.id} placeholder="my-rule" /></label>
        <label class="field"><span>Label</span><input bind:value={ruleEdit.label} /></label>
        <label class="field"><span>Text added to the prompt</span><textarea rows="4" bind:value={ruleEdit.text}></textarea><span class="hint">Variables work here too. Empty text removes your version.</span></label>
      </div>
      <footer><button onclick={() => (ruleEdit = null)}>Cancel</button><button class="primary" disabled={!ruleEdit.id.trim()} onclick={saveRule}>Save rule</button></footer>
    </div>
  </div>
{/if}

<style>
  .layout { display: grid; grid-template-columns: 320px 1fr; gap: 1.2em; }
  .editor textarea { min-height: 300px; height: 40vh; }
  .vars { display: flex; flex-wrap: wrap; gap: 0.3em; align-items: center; }
  .vars .chip { cursor: pointer; font-family: var(--mono); }
  .out { background: var(--bg2); border: 1px solid var(--line); border-radius: 6px; padding: 0.8em; margin: 0; max-height: 40vh; overflow: auto; }
  .rule { padding: 0.3em 0; border-bottom: 1px solid color-mix(in srgb, var(--line) 50%, transparent); }
</style>
