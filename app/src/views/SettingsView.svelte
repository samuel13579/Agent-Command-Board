<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { openPath } from "@tauri-apps/plugin-opener";
  import { api, type Settings } from "../lib/api";
  import { ask, app, fail, saveSettings } from "../lib/state.svelte";
  import { ACTIONS, combo, keyOf } from "../lib/keys";

  const PULSES = [0, 2, 3, 5, 10, 15, 30];
  const NOTICE_KINDS: { id: string; label: string }[] = [
    { id: "question", label: "Questions for you" },
    { id: "vote", label: "Paused votes (ties & needs you)" },
    { id: "runreq", label: "Run requests" },
    { id: "done", label: "Finished work" },
    { id: "out", label: "Agent out of quota" },
    { id: "low", label: "Low quota warnings" },
    { id: "approval", label: "Terminal approval prompts" },
  ];
  let recording = $state("");
  let paid: string[] = $state([]);
  let categoriesDraft = $state("");
  let categoriesSynced = $state("");

  const s = $derived(app.settings!);
  const set = (patch: Partial<Settings>) => saveSettings(patch);

  $effect(() => {
    const joined = (s.categories ?? []).join(", ");
    if (joined !== categoriesSynced) {
      categoriesSynced = joined;
      categoriesDraft = joined;
    }
  });

  const allBoardNames = $derived(
    [...new Set([...app.boards.map((b) => b.name), ...(s.muted_boards ?? [])])].sort((a, b) => a.localeCompare(b)),
  );

  function toggleMutedNotice(kind: string, enabled: boolean) {
    const cur = s.muted_notices ?? [];
    const next = enabled ? cur.filter((x) => x !== kind) : [...new Set([...cur, kind])];
    set({ muted_notices: next });
  }

  function toggleMutedBoard(board: string, enabled: boolean) {
    const cur = s.muted_boards ?? [];
    const next = enabled ? cur.filter((x) => x !== board) : [...new Set([...cur, board])];
    set({ muted_boards: next });
  }

  function parseCategories(raw: string): string[] {
    const out: string[] = [];
    for (const part of raw.split(/[\s,]+/)) {
      const clean = part.trim().toLowerCase().replace(/[^a-z0-9_-]/g, "");
      if (clean && !out.includes(clean)) out.push(clean);
    }
    return out;
  }

  function saveCategories() {
    const next = parseCategories(categoriesDraft);
    categoriesSynced = next.join(", ");
    categoriesDraft = categoriesSynced;
    set({ categories: next });
  }

  async function pickBoards() {
    const d = await open({ directory: true, title: "Folder for boards" });
    if (typeof d === "string") set({ boards_dir: d });
  }
  function record(e: KeyboardEvent) {
    if (!recording) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === "Escape") { recording = ""; return; }
    const c = combo(e);
    if (!c) return;
    set({ keybindings: { ...s.keybindings, [recording]: c } });
    recording = "";
  }
  function resetKey(id: string) {
    const k = { ...s.keybindings };
    delete k[id];
    set({ keybindings: k });
  }
  async function checkPaid() {
    try { paid = await api.paidLines(); } catch (e) { fail(e); }
  }
</script>

<svelte:window onkeydowncapture={record} />

<div class="page">
  <h1>Settings</h1>
  <p class="lead">Saved in {app.info?.settings_file}{app.info?.portable ? " (portable mode)" : ""}.</p>

  <div class="grid">
    <div class="card">
      <h2>You</h2>
      <label class="field"><span>Your name</span><input value={s.user_name} placeholder="human" onchange={(e) => set({ user_name: (e.target as HTMLInputElement).value })} /><span class="hint">How agents address you on boards. Stays on this computer.</span></label>
      <label class="field"><span>Boards folder</span>
        <div class="row"><input class="grow" value={s.boards_dir} onchange={(e) => set({ boards_dir: (e.target as HTMLInputElement).value })} /><button onclick={pickBoards}>Browse…</button><button onclick={() => openPath(s.boards_dir).catch(fail)}>Open</button></div>
        <span class="hint">Each board is a folder here. Keep it outside your projects so boards are never committed.</span></label>
    </div>

    <div class="card">
      <h2>Money</h2>
      <label class="field"><span>Paid usage</span>
        <select value={s.paid_policy} onchange={(e) => set({ paid_policy: (e.target as HTMLSelectElement).value as Settings["paid_policy"] })}>
          <option value="block">Subscription and local only: never start anything billed per token</option>
          <option value="warn">Ask me first</option>
          <option value="allow">Don't check</option>
        </select>
        <span class="hint">The check looks for API keys and settings that switch a tool from your plan to per-token billing. Key values are never read or shown.</span></label>
      <button class="small" onclick={checkPaid}>Check my agents now</button>
      {#each paid as l}<div class="mono tiny" class:bad={l.includes("PAID")}>{l}</div>{/each}
    </div>

    <div class="card">
      <h2>Terminals</h2>
      <label class="field"><span>Where agents run</span>
        <select value={s.terminal} onchange={(e) => set({ terminal: (e.target as HTMLSelectElement).value as Settings["terminal"] })}>
          <option value="builtin">Tabs inside this app</option>
          <option value="external">My OS terminal (Windows Terminal, Terminal.app, …)</option>
        </select><span class="hint">Tabs close when the app quits; OS terminal windows keep running.</span></label>
      <label class="row small"><input type="checkbox" checked={s.approval_alerts} onchange={(e) => set({ approval_alerts: (e.target as HTMLInputElement).checked })} /> Alert me when an agent waits for my approval (tab flashes, sidebar button, notification)</label>
      <label class="field"><span>Fresh session after: {s.stale_minutes ? `${s.stale_minutes} min idle` : "never"}</span>
        <select value={String(s.stale_minutes)} onchange={(e) => set({ stale_minutes: +(e.target as HTMLSelectElement).value })}>
          {#each [0, 5, 10, 15, 30, 60] as m}<option value={String(m)}>{m ? `${m} minutes` : "Never"}</option>{/each}
        </select>
        <span class="hint">Saves tokens. Model providers cache a session's history for a few minutes (5 min to 1 hour); after that, every new message in an old session re-reads its whole history at full price. With this on, a finished agent's tab closes once it has been idle this long, and a new task gets a fresh session instead of the stale one. Tabs waiting for your approval and agents still working are never closed.</span></label>
    </div>

    <div class="card">
      <h2>Check-ins</h2>
      <label class="field"><span>Agents check back in on the board every</span>
        <select value={String(s.pulse_minutes)} onchange={(e) => set({ pulse_minutes: +(e.target as HTMLSelectElement).value })}>
          {#each PULSES as m}<option value={String(m)}>{m ? `${m} minutes` : "Never"}</option>{/each}
        </select>
        <span class="hint">While working, each agent reads the board for questions and open responses, posts its token usage, and posts a one-line status. Added to every prompt you send. The <b>board-pulse</b> skill in the Library does the same if you attach it by hand.</span></label>
      {#each s.agents.filter((x) => x.enabled) as a (a.adapter)}
        <label class="row small"><span class="grow">{a.adapter}</span>
          <select value={a.adapter in s.pulse_overrides ? String(s.pulse_overrides[a.adapter]) : "default"} onchange={(e) => {
            const v = (e.target as HTMLSelectElement).value;
            const o = { ...s.pulse_overrides };
            if (v === "default") delete o[a.adapter]; else o[a.adapter] = +v;
            set({ pulse_overrides: o });
          }}>
            <option value="default">same as above</option>
            {#each PULSES as m}<option value={String(m)}>{m ? `every ${m} min` : "never"}</option>{/each}
          </select>
        </label>
      {/each}
    </div>

    <div class="card">
      <h2>Permissions</h2>
      <p class="small muted">Each agent asks before it runs commands or edits files, unless you pick another mode for it in the dispatch panel (for example "plan first" or "accept edits").</p>
      <label class="row small"><input type="checkbox" checked={s.allow_risky_permissions} onchange={async (e) => {
        const el = e.target as HTMLInputElement;
        if (el.checked && !(await ask("Offer modes that skip all approvals (bypass permissions, --yolo, no sandbox)? Agents could then delete files or run any command without asking you.", { yes: "Offer them", no: "No", danger: true }))) { el.checked = false; return; }
        set({ allow_risky_permissions: el.checked });
      }} /> Offer modes that skip all approvals (risky, off by default)</label>
    </div>

    <div class="card">
      <h2>Look</h2>
      <label class="field"><span>Theme</span>
        <select value={s.theme} onchange={(e) => set({ theme: (e.target as HTMLSelectElement).value as Settings["theme"] })}><option value="dark">Dark</option><option value="light">Light</option><option value="system">Follow the system</option></select></label>
      <label class="field"><span>Text size: {s.font_size}px</span><input type="range" min="11" max="20" value={s.font_size} onchange={(e) => set({ font_size: +(e.target as HTMLInputElement).value })} /></label>
    </div>

    <div class="card">
      <h2>Notifications</h2>
      <label class="row small"><input type="checkbox" checked={s.notifications} onchange={(e) => set({ notifications: (e.target as HTMLInputElement).checked })} /> Desktop popups for board events</label>
      <p class="tiny muted" style="margin: 0.35em 0 0.6em">Muting stops desktop popups only. Sidebar icons, badges and in-app counts stay on.</p>
      <div class="subhead small"><b>By event kind</b></div>
      <div class="switch-grid" class:dimmed={!s.notifications}>
        {#each NOTICE_KINDS as nk (nk.id)}
          <label class="row small">
            <input
              type="checkbox"
              disabled={!s.notifications}
              checked={!(s.muted_notices ?? []).includes(nk.id)}
              onchange={(e) => toggleMutedNotice(nk.id, (e.target as HTMLInputElement).checked)}
            />
            <span>{nk.label}</span>
          </label>
        {/each}
      </div>
      {#if allBoardNames.length}
        <div class="subhead small" style="margin-top: 0.7em"><b>By board</b></div>
        <div class="switch-grid boards-switches" class:dimmed={!s.notifications}>
          {#each allBoardNames as bname (bname)}
            <label class="row small">
              <input
                type="checkbox"
                disabled={!s.notifications}
                checked={!(s.muted_boards ?? []).includes(bname)}
                onchange={(e) => toggleMutedBoard(bname, (e.target as HTMLInputElement).checked)}
              />
              <span class="ellipsis" title={bname}>{bname}</span>
            </label>
          {/each}
        </div>
      {/if}
    </div>

    <div class="card">
      <h2>Work categories</h2>
      <label class="field">
        <span>Categories (lowercase single words)</span>
        <div class="row">
          <input
            class="grow"
            bind:value={categoriesDraft}
            placeholder="e.g. ui, backend, docs, tests, infra"
            onchange={saveCategories}
            onkeydown={(e) => e.key === "Enter" && saveCategories()}
          />
          <button class="small" onclick={saveCategories}>Save</button>
          {#if (s.categories ?? []).length}
            <button class="outline small" onclick={() => { categoriesDraft = ""; saveCategories(); }}>Use defaults</button>
          {/if}
        </div>
        <span class="hint">Used when heads split tasks and in Track record. Leave empty to use the built-in default list.</span>
      </label>
      {#if (s.categories ?? []).length}
        <div class="row wrap" style="gap: 0.3em">
          {#each s.categories as cat (cat)}
            <span class="chip tiny mono">{cat}</span>
          {/each}
        </div>
      {:else}
        <div class="tiny muted">Using the built-in default categories.</div>
      {/if}
    </div>

    <div class="card">
      <h2>Background</h2>
      <label class="row small"><input type="checkbox" checked={s.close_to_tray} onchange={(e) => set({ close_to_tray: (e.target as HTMLInputElement).checked })} /> Closing the window keeps the app in the tray</label>
      <div class="row" style="margin-top: 0.6em"><button class="danger" onclick={async () => (await ask("Quit? Terminal tabs stop.", { yes: "Quit", no: "Stay", danger: true })) && api.quit()}>Quit the app</button></div>
    </div>

    <div class="card">
      <h2>Files</h2>
      <div class="small col">
        <div class="row">Config <code class="grow ellipsis">{app.info?.config_dir}</code><button class="small" onclick={() => openPath(app.info!.config_dir).catch(fail)}>Open</button></div>
        <div class="row">Your adapters <code class="grow ellipsis">{app.info?.adapters_dir}</code></div>
        <div class="row">Templates <code class="grow ellipsis">{app.info?.templates_dir}</code></div>
        <div class="row">Skills <code class="grow ellipsis">{app.info?.skills_dir}</code></div>
        <div class="row">Board tool <code class="grow ellipsis">{app.info?.acb ?? "not found next to the app"}</code></div>
      </div>
      <div class="row" style="margin-top: 0.6em"><button onclick={() => (app.setup = true)}>Run the setup again</button></div>
    </div>
  </div>

  <div class="card" style="margin-top: 1em">
    <h2>Hotkeys</h2>
    <table class="small">
      <tbody>
        {#each ACTIONS as a}
          <tr><td>{a.label}</td>
            <td><button class="small" class:primary={recording === a.id} onclick={() => (recording = a.id)}>{recording === a.id ? "press keys… (Esc cancels)" : keyOf(a.id)}</button></td>
            <td>{#if s.keybindings[a.id]}<button class="ghost small" onclick={() => resetKey(a.id)}>reset</button>{/if}</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
</div>

<style>
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(420px, 1fr)); gap: 1em; }
  .grid .card + .card { margin-top: 0; }
  td { padding: 0.2em 1em 0.2em 0; }
  .bad { color: var(--c-red); }
  .subhead { margin: 0.45em 0 0.3em; color: var(--muted); }
  .switch-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(185px, 1fr)); gap: 0.3em 0.7em; }
  .boards-switches { max-height: 160px; overflow-y: auto; padding-right: 0.2em; }
  .dimmed { opacity: 0.55; }
</style>
