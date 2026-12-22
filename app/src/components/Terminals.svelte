<script lang="ts">
  import { onMount, tick } from "svelte";
  import { Terminal } from "@xterm/xterm";
  import { FitAddon } from "@xterm/addon-fit";
  import { api, on } from "../lib/api";
  import { app, ask, fail, refreshSessions, showSession, toast, waiting } from "../lib/state.svelte";
  import { onAction } from "../lib/keys";
  import { loadSize, resizeHandle } from "../lib/resize";
  import { pasteImages, pathText } from "../lib/drop";

  const TERM_KEY = "termHeight";
  const TERM_DEFAULT = 320;
  const TERM_MIN = 140;
  const termMax = () => Math.max(TERM_MIN, typeof window !== "undefined" ? window.innerHeight - 180 : 800);

  app.termHeight = loadSize(TERM_KEY, TERM_DEFAULT, TERM_MIN, termMax());

  interface Term { term: Terminal; fit: FitAddon; el: HTMLDivElement; }
  const terms = new Map<number, Term>();
  const ensuring = new Set<number>();
  const pendingChunks = new Map<number, string[]>();
  const knownIds = new Set<number>();
  let initialized = false;
  let pendingFocusId: number | null = null;
  let focusSeq = 0;
  let host: HTMLDivElement | undefined = $state();

  function themeColors() {
    const cs = getComputedStyle(document.documentElement);
    const v = (n: string) => cs.getPropertyValue(n).trim();
    return { background: v("--bg"), foreground: v("--text"), cursor: v("--accent"), selectionBackground: "#3a4a6a88" };
  }

  async function ensure(id: number) {
    if (terms.has(id) || ensuring.has(id) || !host) return;
    ensuring.add(id);
    pendingChunks.set(id, []);
    try {
      const back = await api.ptyScrollback(id).catch(() => "");
      if (!app.sessions.some((s) => s.id === id) || terms.has(id) || !host) return;
      const el = document.createElement("div");
      el.className = "term";
      host.appendChild(el);
      const term = new Terminal({ fontFamily: getComputedStyle(document.documentElement).getPropertyValue("--mono"), fontSize: (app.settings?.font_size ?? 14) - 1, theme: themeColors(), scrollback: 8000, cursorBlink: true, allowProposedApi: true });
      const fit = new FitAddon();
      term.loadAddon(fit);
      term.open(el);
      // A pasted picture is saved as a file and its path typed in: agents open it from there.
      pasteImages(el, (paths) => term.paste(`${pathText(paths)} `));
      term.onData((d) => api.ptyWrite(id, d).catch(() => {}));
      term.onResize(({ cols, rows }) => {
        if (cols >= 10 && rows >= 2) api.ptyResize(id, cols, rows).catch(() => {});
      });
      // Never let a hidden/inactive terminal consume keystrokes; Ctrl+C copies when selected, Ctrl+V pastes.
      term.attachCustomKeyEventHandler((e) => {
        if (!app.termOpen || app.activeSession !== id) {
          term.blur();
          return false;
        }
        if (e.type !== "keydown") return true;
        const k = e.key.toLowerCase();
        if (e.ctrlKey && !e.altKey && k === "c" && (term.hasSelection() || e.shiftKey)) {
          if (term.hasSelection()) navigator.clipboard.writeText(term.getSelection()).catch(() => {});
          return false;
        }
        // On a Mac paste is Cmd+V, and Ctrl+V belongs to the program in the terminal.
        if (e.ctrlKey && !e.altKey && k === "v" && !/mac/i.test(navigator.platform)) {
          // Leave it to the browser's paste event: the terminal takes text from it, pasteImages takes pictures.
          return false;
        }
        return true;
      });
      if (back) term.write(back);
      const queued = pendingChunks.get(id)?.join("") ?? "";
      if (queued && !back.endsWith(queued)) term.write(queued);
      terms.set(id, { term, fit, el });
      layout();
      if (pendingFocusId === id && app.termOpen && app.activeSession === id) {
        const seq = focusSeq;
        requestAnimationFrame(() => {
          if (seq === focusSeq && pendingFocusId === id && app.termOpen && app.activeSession === id) {
            pendingFocusId = null;
            term.focus();
          }
        });
      }
    } finally {
      ensuring.delete(id);
      pendingChunks.delete(id);
    }
  }

  // A terminal takes the keyboard only when you ask for it: click its tab or the terminal itself, open the dock,
  // "Open terminal" (each bumps app.termFocus). A worker tab opening, new output, refreshes and resizes never
  // move focus, so typing in the post box or the task box always stays there.
  function layout() {
    for (const [id, t] of terms) {
      const show = id === app.activeSession && app.termOpen;
      if (!show && document.activeElement && t.el.contains(document.activeElement)) {
        t.term.blur();
      }
      t.el.style.display = show ? "block" : "none";
      if (show) {
        requestAnimationFrame(() => {
          if (app.termOpen && app.activeSession === id && t.el.clientWidth > 40 && t.el.clientHeight > 40) {
            try { t.fit.fit(); } catch {}
          }
        });
      }
    }
  }
  function want(id?: number) {
    if (id !== undefined) app.activeSession = id;
    app.termOpen = true;
    app.termFocus++;
  }
  function closeDock() {
    app.termOpen = false;
    pendingFocusId = null;
    focusSeq++;
    for (const [, t] of terms) {
      if (document.activeElement && t.el.contains(document.activeElement)) t.term.blur();
    }
  }
  $effect(() => {
    if (!app.termFocus) return;
    const targetId = app.activeSession;
    pendingFocusId = targetId;
    const seq = ++focusSeq;
    tick().then(() => requestAnimationFrame(() => {
      if (seq !== focusSeq || !app.termOpen || app.activeSession !== targetId) return;
      const t = terms.get(targetId);
      if (t) {
        pendingFocusId = null;
        t.term.focus();
      }
    }));
  });

  $effect(() => {
    // Track sessions: create views for new ones, drop closed ones, auto-open without stealing focus.
    const current = app.sessions;
    const ids = new Set(current.map((s) => s.id));
    let removed = 0;
    for (const [id, t] of terms) {
      if (!ids.has(id)) {
        if (document.activeElement && t.el.contains(document.activeElement)) t.term.blur();
        t.term.dispose();
        t.el.remove();
        terms.delete(id);
        removed++;
      }
    }
    let added: typeof current = [];
    if (!initialized) {
      for (const s of current) knownIds.add(s.id);
      initialized = true;
    } else {
      added = current.filter((s) => !knownIds.has(s.id));
      knownIds.clear();
      for (const s of current) knownIds.add(s.id);
    }
    let activeChanged = false;
    if (added.length) {
      const newest = added[added.length - 1];
      if (app.activeSession !== newest.id) {
        app.activeSession = newest.id;
        activeChanged = true;
      }
      // Open dock to show the new terminal, NEVER bump app.termFocus.
      app.termOpen = true;
    } else if (current.length && !ids.has(app.activeSession)) {
      app.activeSession = current[current.length - 1].id;
      activeChanged = true;
    }
    const missingView = current.some((s) => !terms.has(s.id));
    const topologyChanged = added.length > 0 || removed > 0 || activeChanged;
    if (topologyChanged || missingView) {
      tick().then(async () => {
        for (const s of app.sessions) await ensure(s.id);
        layout();
      });
    }
  });

  $effect(() => {
    void app.activeSession; void app.termOpen; void app.termHeight;
    tick().then(layout);
  });

  $effect(() => {
    void app.settings?.theme;
    const fsize = (app.settings?.font_size ?? 14) - 1;
    requestAnimationFrame(() => {
      const colors = themeColors();
      for (const [, t] of terms) {
        t.term.options.theme = colors;
        t.term.options.fontSize = fsize;
        if (app.termOpen && t.el.clientWidth > 40 && t.el.clientHeight > 40) try { t.fit.fit(); } catch {}
      }
    });
  });

  onMount(() => {
    const onFocusIn = (e: FocusEvent) => {
      const target = e.target;
      if (target instanceof HTMLElement && !target.closest(".xterm") && target.matches("input, textarea, select, [contenteditable='true']")) {
        pendingFocusId = null;
        focusSeq++;
      }
    };
    window.addEventListener("focusin", onFocusIn, true);
    const un = [
      on<{ id: number; data: string }>("pty-data", ({ id, data }) => {
        const t = terms.get(id);
        if (t) t.term.write(data);
        else if (ensuring.has(id)) pendingChunks.get(id)?.push(data);
      }),
    ];
    const off = onAction("terminal.shell", () => newShell());
    const ro = new ResizeObserver(() => layout());
    if (host) ro.observe(host);
    return () => {
      window.removeEventListener("focusin", onFocusIn, true);
      un.forEach((p) => p.then((f) => f()));
      off();
      ro.disconnect();
    };
  });

  async function newShell() {
    const b = app.boards.find((x) => x.name === app.board);
    try {
      const s = await api.ptyShell(b?.project || "", b?.name || "");
      await refreshSessions();
      want(s.id);
    } catch (e) { fail(e); }
  }

  async function close(id: number, e: MouseEvent) {
    e.stopPropagation();
    const s = app.sessions.find((x) => x.id === id);
    if (s?.alive && !(await ask(`Stop "${s.title}"? The program in this tab will be closed.`, { yes: "Stop it", no: "Keep it" }))) return;
    await api.ptyKill(id);
    await refreshSessions();
  }

  // Tabs whose program ended, or whose agent finished and sat idle: safe to close in one go.
  const finished = $derived(app.sessions.filter((s) => !s.alive || (s.agent && !s.attention && s.idle_secs >= 120 && doneAgents().has(`${s.board}|${s.agent}`))));
  function doneAgents() {
    const set = new Set<string>();
    for (const b of app.boards) for (const a of b.agents) if (["done", "left", "out"].includes(a.state)) set.add(`${b.name}|${a.name}`);
    return set;
  }
  // Move a running agent out of the app: its screen is saved and it starts again in its own terminal window,
  // picking up the same conversation (the same thing closing the app offers).
  async function popOut(id: number, e: MouseEvent) {
    e.stopPropagation();
    const s = app.sessions.find((x) => x.id === id);
    if (!s || !(await ask(`Move "${s.title}" to its own terminal window? It moves at its next pause (so no step is cut off), restarts there in the same conversation and is told to carry on; this tab closes.`, { yes: "Move it", no: "Keep it here" }))) return;
    toast(`Moving ${s.title} at its next pause…`, "ok", undefined, 4000);
    try {
      const msg = await api.ptyPopOut(id);
      toast(msg || `${s.title} moved to its own window`, "ok", undefined, 8000);
    } catch (err) { fail(err); }
    await refreshSessions();
  }

  async function closeFinished() {
    for (const s of finished) await api.ptyKill(s.id).catch(() => {});
    await refreshSessions();
  }
  const active = $derived(app.sessions.find((s) => s.id === app.activeSession));
  const approvals = $derived(waiting());
  // Idle time shown on tabs refreshes with the session list; poll it gently while the dock is open.
  onMount(() => { const t = setInterval(() => { if (app.termOpen && app.sessions.length) refreshSessions(); }, 15000); return () => clearInterval(t); });
  const idle = (s: number) => (s < 60 ? "" : s < 3600 ? `idle ${Math.floor(s / 60)} min` : `idle ${Math.floor(s / 3600)} h`);
</script>

<div class="dock">
  {#if app.termOpen}
    <div
      class="resize-handle row edge-top"
      role="separator"
      aria-orientation="horizontal"
      aria-label="Resize terminal dock"
      aria-valuemin={TERM_MIN}
      aria-valuemax={termMax()}
      aria-valuenow={app.termHeight}
      title="Drag to resize terminal · Double-click to reset"
      use:resizeHandle={{
        key: TERM_KEY,
        axis: "y",
        dir: -1,
        get: () => app.termHeight,
        set: (v) => (app.termHeight = v),
        fallback: TERM_DEFAULT,
        min: TERM_MIN,
        max: termMax,
        onEnd: () => layout(),
      }}
    ></div>
  {/if}
  <div class="tabs">
    <button class="outline small" onclick={() => (app.termOpen ? closeDock() : want())} title="Show or hide terminals">{app.termOpen ? "▾" : "▸"} Terminals</button>
    {#if approvals.length && !app.termOpen}<button class="small needbtn" onclick={() => showSession(approvals[0].id)}>⚠ {approvals.length} waiting for approval</button>{/if}
    <div class="tablist">
      {#each app.sessions as s (s.id)}
        <div class="tab" class:active={s.id === app.activeSession && app.termOpen} class:need={!!s.attention} role="tab" tabindex="0" aria-selected={s.id === app.activeSession}
          onclick={() => want(s.id)} onkeydown={(e) => e.key === "Enter" && want(s.id)}
          title="{s.attention ? `Waiting for your approval: ${s.attention}\n` : ""}{s.command}\n{s.cwd}\nstarted {s.started}{s.idle_secs >= 60 ? ` · ${idle(s.idle_secs)}` : ""}">
          {#if s.attention}<span class="bang">!</span>{:else}<span class="dot" style:background={s.alive ? "var(--c-green)" : "var(--muted)"}></span>{/if}
          <span class="ellipsis">{s.title}</span>
          {#if s.alive && !s.attention && s.idle_secs >= 60}<span class="tiny muted">{idle(s.idle_secs).replace("idle ", "")}</span>{/if}
          {#if s.alive && s.agent}<button class="ghost small x" aria-label="Move to its own terminal window" title="Move to its own terminal window (keeps working after the app closes)" onclick={(e) => popOut(s.id, e)}>⇱</button>{/if}
          <button class="ghost small x" aria-label="Close tab" onclick={(e) => close(s.id, e)}>✕</button>
        </div>
      {/each}
    </div>
    {#if finished.length}<button class="outline small" onclick={closeFinished} title="Close tabs whose agent finished (posted done/bye) or whose program ended">Close finished ({finished.length})</button>{/if}
    <button class="outline small" onclick={newShell} title="New shell in the current board's project">+ Shell</button>
  </div>
  {#if app.termOpen && active?.attention}
    <div class="needbar small"><b>{active.title}</b> is waiting for your approval: <span class="mono">{active.attention}</span>. Read the request below and answer it in the terminal (usually arrow keys + Enter, or y/n).</div>
  {/if}
  <div class="host" bind:this={host} class:hidden={!app.termOpen}>
    {#if app.termOpen && !app.sessions.length}<div class="empty small">No terminals. Dispatch a task, or open a shell with + Shell.</div>{/if}
  </div>
</div>

<style>
  .dock { border-top: 1px solid var(--line); background: var(--bg); display: flex; flex-direction: column; min-height: 0; position: relative; }
  .tabs { display: flex; align-items: center; gap: 0.4em; padding: 0 0.4em; height: 33px; background: var(--bg2); flex: none; }
  .tablist { display: flex; gap: 2px; overflow-x: auto; flex: 1; min-width: 0; }
  .tab { display: flex; align-items: center; gap: 0.4em; padding: 0.15em 0.3em 0.15em 0.6em; border-radius: 6px 6px 0 0; cursor: pointer; max-width: 240px; color: var(--muted); font-size: 0.9em; }
  .tab.active { background: var(--bg); color: var(--text); }
  .x { padding: 0 0.3em; }
  .tab.need { color: var(--text); background: color-mix(in srgb, var(--c-yellow) 25%, var(--bg2)); animation: needglow 1.4s ease-in-out infinite; }
  .tab.need.active { background: color-mix(in srgb, var(--c-yellow) 30%, var(--bg)); }
  @keyframes needglow { 0%, 100% { box-shadow: inset 0 -2px 0 var(--c-yellow); } 50% { box-shadow: inset 0 -2px 0 transparent; } }
  .bang { width: 15px; height: 15px; border-radius: 50%; background: var(--c-yellow-fill); color: var(--badge-text); font-weight: 800; font-size: 11px; display: grid; place-items: center; flex: none; }
  .needbtn { background: color-mix(in srgb, var(--c-yellow) 25%, var(--panel)); border-color: color-mix(in srgb, var(--c-yellow) 60%, var(--line)); white-space: nowrap; }
  .needbar { padding: 0.35em 0.8em; background: color-mix(in srgb, var(--c-yellow) 16%, var(--bg2)); border-bottom: 1px solid color-mix(in srgb, var(--c-yellow) 45%, var(--line)); flex: none; }
  .host { flex: 1; min-height: 0; padding: 4px 0 0 8px; position: relative; }
  .host.hidden { display: none; }
  .host :global(.term) { height: 100%; }
</style>
