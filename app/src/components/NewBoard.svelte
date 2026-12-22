<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { app, fail, refreshBoards, toast } from "../lib/state.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let project = $state("");
  let name = $state("");
  let busy = $state(false);
  let existing = $state(false);
  const folder = $derived(name.trim().replace(/\s+/g, "-").replace(/[^A-Za-z0-9_-]/g, "").replace(/^-+|-+$/g, ""));
  const sep = $derived(app.settings?.boards_dir.includes("\\") ? "\\" : "/");

  async function pick() {
    const d = await open({ directory: true, title: "Project folder" });
    if (typeof d === "string") {
      project = d;
      if (!name) name = d.split(/[\\/]/).filter(Boolean).pop() ?? "";
    }
  }
  async function create() {
    busy = true;
    try {
      const b = await api.newBoard(existing ? project : "", name);
      await refreshBoards();
      app.board = b;
      app.view = "board";
      toast(`Board ${b} ready. Dispatch a task to start.`, "ok");
      onclose();
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="modal-back" role="presentation" onclick={onclose}>
  <div class="modal" style="width: 560px" role="dialog" aria-label="New board" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && onclose()}>
    <header><h2 class="grow">New board</h2></header>
    <div class="body">
      <label class="field"><span>Name</span><input bind:value={name} placeholder="e.g. Make a website" onkeydown={(e) => e.key === "Enter" && folder && !existing && create()} />
        {#if !existing}<span class="hint">Folder: {app.settings?.boards_dir}{sep}{folder || "…"}<br />The board's log (one file per day), daily summaries, notes and the agents' work all go in this one folder.</span>{/if}</label>
      <label class="row small"><input type="checkbox" bind:checked={existing} /> The work is in a project folder I already have</label>
      {#if existing}
        <label class="field"><span>Project folder</span>
          <div class="row"><input class="grow" bind:value={project} placeholder="C:\code\my-app or ~/code/my-app" /><button onclick={pick}>Browse…</button></div>
          <span class="hint">The agents work there; the board's log and notes still go in {app.settings?.boards_dir}.</span>
        </label>
      {/if}
    </div>
    <footer><button onclick={onclose}>Cancel</button><button class="primary" disabled={busy || !(existing ? project : folder)} onclick={create}>Create board</button></footer>
  </div>
</div>
