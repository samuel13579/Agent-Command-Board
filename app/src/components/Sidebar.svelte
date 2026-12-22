<script lang="ts">
  import { onMount } from "svelte";
  import type { BoardSummary } from "../lib/api";
  import {
    AGENT_STATE_META,
    BOARD_STATUSES,
    agentChipCode,
    boardHeadline,
    boardTooltip,
    effectiveStatus,
    statusRank,
    type BoardStatus,
  } from "../lib/boardStatus";
  import { app, focusBoardItem, openBoardAttention, saveSettings, showSession, waiting, type ViewName } from "../lib/state.svelte";
  import { botColor } from "../lib/util";
  import { keyOf } from "../lib/keys";
  import { loadSize, resizeHandle } from "../lib/resize";
  import BoardStatusIcon from "./BoardStatusIcon.svelte";
  import NewBoard from "./NewBoard.svelte";

  const SIDE_KEY = "sidebar";
  const SIDE_DEFAULT = 264;
  const SIDE_MIN = 200;
  const SIDE_MAX = 480;

  const initialSideWidth = loadSize(SIDE_KEY, SIDE_DEFAULT, SIDE_MIN, SIDE_MAX);
  let sideWidth = $state(initialSideWidth);
  function applySideWidth(w: number) {
    sideWidth = w;
    if (typeof document !== "undefined") document.documentElement.style.setProperty("--side-w", `${w}px`);
  }
  if (typeof document !== "undefined") document.documentElement.style.setProperty("--side-w", `${initialSideWidth}px`);
  onMount(() => applySideWidth(sideWidth));

  const NAV: { id: ViewName; label: string; icon: string }[] = [
    { id: "plan", label: "Plan a task", icon: "M9 18h6M10 22h4M12 2a7 7 0 0 0-4 12.7V17h8v-2.3A7 7 0 0 0 12 2z" },
    { id: "chat", label: "Chat", icon: "M4 5h16v10H8l-4 4z" },
    { id: "models", label: "Models & agents", icon: "M12 3v4M12 17v4M3 12h4M17 12h4M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8z" },
    { id: "library", label: "Library", icon: "M5 4h4v16H5zM10 4h4v16h-4zM15 5l3.5-1 3 15-3.5 1z" },
    { id: "prompts", label: "Prompts", icon: "M4 6h16M4 12h10M4 18h7" },
    { id: "track", label: "Track record", icon: "M4 20V10M10 20V4M16 20v-7M22 20H2" },
    { id: "settings", label: "Settings", icon: "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM4 12h2M18 12h2M12 4v2M12 18v2M6.3 6.3l1.4 1.4M16.3 16.3l1.4 1.4M6.3 17.7l1.4-1.4M16.3 7.7l1.4-1.4" },
    { id: "help", label: "Getting started", icon: "M12 17v.01M9.5 9a2.5 2.5 0 1 1 3.5 2.3c-.6.3-1 .9-1 1.6V14M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18z" },
  ];

  let adding = $state(false);
  let showLegend = $state(false);
  let boardFilter = $state("");
  let frozenOrder = $state<string[] | null>(null);

  const approvals = $derived(waiting());
  const approvalsFor = (board: string) => approvals.filter((s) => s.board === board);
  const statusOf = (b: BoardSummary): BoardStatus => effectiveStatus(b, approvalsFor(b.name).length);

  // Priority-sorted boards (needs_you first, then blocked, working, done, idle),
  // keeping sub-boards grouped directly under their parent.
  const liveOrdered = $derived.by(() => {
    const indexMap = new Map(app.boards.map((b, i) => [b.name, i]));
    const names = new Set(app.boards.map((b) => b.name));
    const top = app.boards.filter((b) => !b.config.parent || !names.has(b.config.parent));

    const groups = top.map((parent) => {
      const children = app.boards
        .filter((c) => c.config.parent === parent.name)
        .sort((a, b) => {
          const r = statusRank(statusOf(a)) - statusRank(statusOf(b));
          return r !== 0 ? r : (indexMap.get(a.name) ?? 0) - (indexMap.get(b.name) ?? 0);
        });
      const groupRank = Math.min(statusRank(statusOf(parent)), ...children.map((c) => statusRank(statusOf(c))));
      return { parent, children, groupRank, origIdx: indexMap.get(parent.name) ?? 0 };
    });

    groups.sort((a, b) => (a.groupRank !== b.groupRank ? a.groupRank - b.groupRank : a.origIdx - b.origIdx));
    return groups.flatMap((g) => [g.parent, ...g.children]);
  });

  // While the pointer is over the board list, freeze the row order so rows never jump under the mouse.
  const ordered = $derived.by(() => {
    let list: BoardSummary[];
    if (frozenOrder) {
      const byName = new Map(liveOrdered.map((b) => [b.name, b]));
      const kept = frozenOrder.map((n) => byName.get(n)).filter((b): b is BoardSummary => !!b);
      const seen = new Set(kept.map((b) => b.name));
      const added = liveOrdered.filter((b) => !seen.has(b.name));
      list = [...kept, ...added];
    } else {
      list = liveOrdered;
    }
    const q = boardFilter.trim().toLowerCase();
    if (!q) return list;
    return list.filter(
      (b) =>
        b.name.toLowerCase().includes(q) ||
        b.config.description.toLowerCase().includes(q) ||
        (b.headline ?? "").toLowerCase().includes(q),
    );
  });

  function onListEnter() {
    if (!frozenOrder) frozenOrder = liveOrdered.map((b) => b.name);
  }
  function onListLeave() {
    frozenOrder = null;
  }

  function selectBoard(b: BoardSummary) {
    if (statusOf(b) === "needs_you") {
      openBoardAttention(b);
    } else {
      app.board = b.name;
      app.view = "board";
    }
  }

  // Clicking the open page again closes it (back to the board).
  const toggle = (v: ViewName) => (app.view = app.view === v ? "board" : v);

  function cycleTheme() {
    const order = ["dark", "light", "system"] as const;
    const cur = app.settings?.theme ?? "dark";
    const next = order[(order.indexOf(cur) + 1) % order.length];
    saveSettings({ theme: next });
  }

  const themeBadge = $derived.by(() => {
    const t = app.settings?.theme ?? "dark";
    if (t === "light") return "☀ Light";
    if (t === "system") return "◐ Auto";
    return "☾ Dark";
  });
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && showLegend) showLegend = false; }} />

<nav aria-label="Main navigation">
  <div class="brand">
    <img src="/icon.svg" alt="" width="26" height="26" />
    <div>
      <div class="name">Agent Command Board</div>
      <div class="tiny muted">v{app.info?.version}</div>
    </div>
  </div>

  {#if approvals.length}
    <button
      class="approve"
      onclick={() => showSession(approvals[0].id)}
      title={approvals.map((s) => `${s.title}: ${s.attention}`).join("\n")}
    >
      <span class="pulse" aria-hidden="true"></span>
      <span class="grow">{approvals.length === 1 ? `${approvals[0].agent || approvals[0].title} needs approval` : `${approvals.length} agents need approval`}</span>
      <span class="tiny">Open ›</span>
    </button>
  {/if}

  <div class="section-title row boards-head">
    <span>Boards</span>
    <button
      class="ghost tiny legend-btn"
      class:open={showLegend}
      aria-label="Board status icon legend"
      aria-expanded={showLegend}
      title="What the board status icons mean"
      onclick={() => (showLegend = !showLegend)}
    >?</button>
    <button class="outline small right" title="Make a new board in your boards folder" onclick={() => (adding = true)}>+ New board</button>
  </div>

  {#if showLegend}
    <div class="legend-pop" role="region" aria-label="Board status legend">
      <div class="row legend-head">
        <span class="tiny muted"><b>Board status icons</b></span>
        <button class="ghost tiny right" aria-label="Close legend" onclick={() => (showLegend = false)}>✕</button>
      </div>
      {#each BOARD_STATUSES as st (st.status)}
        <div class="legend-row">
          <BoardStatusIcon status={st.status} size={14} animated={false} />
          <div class="legend-copy">
            <span class="tiny"><b>{st.label}</b></span>
            <span class="tiny muted">{st.description}</span>
          </div>
        </div>
      {/each}
      <div class="legend-foot tiny muted">
        Chips show active agents (e.g. <code>cl</code>, <code>cx</code>, <code>ag</code>) and their state colour.
      </div>
    </div>
  {/if}

  {#if app.boards.length > 5}
    <input class="bsearch small" bind:value={boardFilter} placeholder="Filter boards…" aria-label="Filter boards" />
  {/if}

  <div class="boards scroll" role="list" onmouseenter={onListEnter} onmouseleave={onListLeave}>
    {#each ordered as b (b.name)}
      {@const boardApprovals = approvalsFor(b.name)}
      {@const st = effectiveStatus(b, boardApprovals.length)}
      {@const headline = boardHeadline(b, boardApprovals)}
      {@const isChild = !!b.config.parent && app.boards.some((x) => x.name === b.config.parent)}
      {@const visibleAgents = b.agents.filter((a) => a.state !== "absent")}
      {@const tip = boardTooltip(b, boardApprovals.length)}
      <div
        class="board status-{st}"
        class:child={isChild}
        class:active={app.view === "board" && app.board === b.name}
        role="button"
        tabindex="0"
        title={tip}
        aria-current={app.view === "board" && app.board === b.name ? "page" : undefined}
        onclick={() => selectBoard(b)}
        onkeydown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            selectBoard(b);
          }
        }}
      >
        <div class="row top-row">
          <BoardStatusIcon status={st} size={15} title={tip} />
          <span class="grow ellipsis bname">
            {b.config.parent && b.name.startsWith(`${b.config.parent}-`) ? `↳ ${b.name.slice(b.config.parent.length + 1)}` : b.name}
          </span>
          <span class="pills">
            {#if boardApprovals.length}
              <button
                class="need-pill warn"
                title="Open terminal waiting for your approval"
                onclick={(e) => { e.stopPropagation(); showSession(boardApprovals[0].id); }}
              >approve</button>
            {/if}
            {#if b.needs?.votes || b.paused}
              <button
                class="need-pill warn"
                title="Jump to paused vote"
                onclick={(e) => { e.stopPropagation(); focusBoardItem(b.name, "vote"); }}
              >vote{b.needs?.votes > 1 ? ` ${b.needs.votes}` : ""}</button>
            {/if}
            {#if b.needs?.questions}
              <button
                class="need-pill warn"
                title="{b.needs.questions} question{b.needs.questions === 1 ? '' : 's'} waiting for your answer"
                onclick={(e) => { e.stopPropagation(); focusBoardItem(b.name, "question"); }}
              >{b.needs.questions}Q</button>
            {/if}
            {#if b.needs?.run_requests}
              <button
                class="need-pill warn"
                title="{b.needs.run_requests} run request{b.needs.run_requests === 1 ? '' : 's'} waiting for you"
                onclick={(e) => { e.stopPropagation(); focusBoardItem(b.name, "runreq"); }}
              >run{b.needs.run_requests > 1 ? ` ${b.needs.run_requests}` : ""}</button>
            {/if}
          </span>
        </div>

        {#if headline}
          <div class="headline tiny ellipsis" class:urgent={st === "needs_you"} class:blocked={st === "blocked"}>{headline}</div>
        {/if}

        {#if visibleAgents.length}
          <div class="row wrap agents">
            {#each visibleAgents as a (a.code)}
              {@const am = AGENT_STATE_META[a.state] ?? { label: a.state, color: "var(--muted)" }}
              <span
                class="agent-chip state-{a.state}"
                style:--ac={am.color}
                title="{a.name} ({am.label}){a.detail ? `: ${a.detail}` : ''}"
              >
                <span class="adot" aria-hidden="true"></span>
                <span class="acode" style:color={botColor(a.code)}>{agentChipCode(a)}</span>
              </span>
            {/each}
          </div>
        {/if}
      </div>
    {:else}
      <div class="muted small pad">{boardFilter ? "No matching boards." : "No boards yet. Make one for a project folder, or try the demo in Getting started."}</div>
    {/each}
  </div>

  <div class="nav">
    {#each NAV as n}
      <button class="navbtn" class:active={app.view === n.id} onclick={() => toggle(n.id)} title={app.view === n.id ? "Close (back to the board)" : keyOf(`view.${n.id}`) || undefined}>
        <svg viewBox="0 0 24 24" width="17" height="17" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d={n.icon} /></svg>
        {n.label}
      </button>
    {/each}
  </div>

  <div class="foot-utils">
    <button class="outline small grow" onclick={cycleTheme} title="Switch theme (Dark / Light / Auto)">{themeBadge}</button>
    <button class="outline small" onclick={() => (app.helpKeys = true)} title="Keyboard shortcuts (F1)">? Keys</button>
  </div>
  <div
    class="resize-handle col edge-right"
    role="separator"
    aria-orientation="vertical"
    aria-label="Resize sidebar"
    aria-valuemin={SIDE_MIN}
    aria-valuemax={SIDE_MAX}
    aria-valuenow={sideWidth}
    title="Drag to resize sidebar · Double-click to reset"
    use:resizeHandle={{
      key: SIDE_KEY,
      axis: "x",
      dir: 1,
      get: () => sideWidth,
      set: applySideWidth,
      fallback: SIDE_DEFAULT,
      min: SIDE_MIN,
      max: () => Math.min(SIDE_MAX, Math.max(SIDE_MIN, window.innerWidth - 360)),
    }}
  ></div>
</nav>
{#if adding}<NewBoard onclose={() => (adding = false)} />{/if}

<style>
  nav { position: relative; min-width: 0; background: var(--bg2); border-right: 1px solid var(--line); display: flex; flex-direction: column; min-height: 0; padding: 0.7em 0.6em; }
  .brand { display: flex; gap: 0.6em; align-items: center; padding: 0.2em 0.4em 0.6em; min-width: 0; }
  .brand > div { min-width: 0; }
  .name { font-weight: 700; letter-spacing: 0.01em; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .boards-head { padding: 0 0.25em; gap: 0.35em; }
  .legend-btn {
    width: 20px;
    height: 20px;
    padding: 0;
    border-radius: 999px;
    border: 1px solid var(--line);
    display: inline-flex;
    align-items: center;
    justify-content: center;
    font-weight: 700;
    line-height: 1;
  }
  .legend-btn.open { border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }
  .legend-pop {
    margin: 0.2em 0.1em 0.45em;
    padding: 0.55em 0.65em;
    max-height: 32vh;
    overflow-y: auto;
    background: var(--panel);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    box-shadow: var(--shadow-sm);
    display: flex;
    flex-direction: column;
    gap: 0.38em;
  }
  .legend-head { gap: 0.3em; }
  .legend-row { display: flex; align-items: flex-start; gap: 0.45em; }
  .legend-copy { display: flex; flex-direction: column; line-height: 1.3; min-width: 0; }
  .legend-foot { border-top: 1px solid var(--line); padding-top: 0.35em; line-height: 1.35; }
  .bsearch { margin: 0 0.2em 0.35em; width: calc(100% - 0.4em); }
  .boards { flex: 1; min-height: 80px; display: flex; flex-direction: column; gap: 3px; }
  .board {
    text-align: left;
    background: transparent;
    border: 1px solid transparent;
    border-left: 3px solid transparent;
    padding: 0.42em 0.52em;
    border-radius: var(--radius-sm);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 0.2em;
    transition: background-color 120ms ease, border-color 120ms ease;
  }
  .board:hover { background: var(--panel); border-color: var(--line); }
  .board:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .board.status-needs_you {
    border-left-color: var(--c-yellow);
    background: color-mix(in srgb, var(--attn-bg) 35%, transparent);
  }
  .board.status-blocked {
    border-left-color: var(--c-red);
    background: color-mix(in srgb, var(--bad-bg) 32%, transparent);
  }
  .board.status-working {
    border-left-color: color-mix(in srgb, var(--c-green) 55%, transparent);
  }
  .board.active {
    background: var(--panel);
    border-color: var(--line-strong);
    border-left-color: var(--accent);
  }
  .board.status-needs_you.active { border-left-color: var(--c-yellow); }
  .board.status-blocked.active { border-left-color: var(--c-red); }
  .top-row { gap: 0.38em; min-width: 0; }
  .bname { font-weight: 600; }
  .board.child { margin-left: 0.9em; padding-top: 0.32em; padding-bottom: 0.32em; }
  .board.child .bname { font-weight: 500; }
  .pills { display: inline-flex; align-items: center; gap: 3px; flex: none; }
  .need-pill {
    font-size: 0.72em;
    font-weight: 700;
    padding: 0.05em 0.42em;
    border-radius: 999px;
    line-height: 1.35;
    box-shadow: none;
  }
  .need-pill.warn {
    background: var(--c-yellow-fill);
    color: var(--badge-text);
    border: 1px solid color-mix(in srgb, var(--c-yellow) 70%, var(--line));
  }
  .need-pill.warn:hover { filter: brightness(1.06); border-color: var(--c-yellow); background: var(--c-yellow-fill); }
  .headline {
    padding-left: 1.45em;
    color: var(--muted);
    line-height: 1.3;
  }
  .headline.urgent { color: var(--text); }
  .headline.blocked { color: var(--c-red); }
  .agents { gap: 4px; padding-left: 1.45em; margin-top: 1px; }
  .agent-chip {
    display: inline-flex;
    align-items: center;
    gap: 0.25em;
    padding: 0.02em 0.38em;
    border-radius: 999px;
    border: 1px solid color-mix(in srgb, var(--ac) 45%, var(--line));
    background: color-mix(in srgb, var(--ac) 10%, var(--panel));
    font-size: 0.72em;
    line-height: 1.35;
  }
  .agent-chip.state-left, .agent-chip.state-away { opacity: 0.65; }
  .adot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ac);
    flex: none;
  }
  .acode { font-family: var(--mono); font-weight: 600; }
  .nav { display: flex; flex-direction: column; gap: 2px; border-top: 1px solid var(--line); padding-top: 0.5em; margin-top: 0.5em; }
  .navbtn { display: flex; align-items: center; gap: 0.6em; text-align: left; background: transparent; border-color: transparent; color: var(--muted); box-shadow: none; min-width: 0; overflow: hidden; }
  .navbtn svg { flex: none; }
  .navbtn:hover { color: var(--text); background: var(--panel); border-color: var(--line); }
  .navbtn.active { color: var(--text); background: var(--panel); border-color: var(--line-strong); }
  .foot-utils { display: flex; gap: 0.4em; margin-top: 0.55em; padding-top: 0.55em; border-top: 1px solid var(--line); }
  .foot-utils button { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .pad { padding: 0.5em; }
  .approve {
    display: flex; align-items: center; gap: 0.55em; text-align: left; margin: 0 0.1em 0.6em; padding: 0.55em 0.7em; border-radius: var(--radius-sm);
    background: var(--attn-bg); border: 1px solid color-mix(in srgb, var(--c-yellow) 70%, var(--line)); color: var(--text); font-weight: 600;
  }
  .approve .grow { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .approve .tiny { flex: none; }
  .approve:hover { border-color: var(--c-yellow); }
  .pulse { width: 10px; height: 10px; border-radius: 50%; background: var(--c-yellow-fill); flex: none; animation: pulse 1.2s ease-in-out infinite; }
  @keyframes pulse { 0%, 100% { opacity: 1; transform: scale(1); } 50% { opacity: 0.35; transform: scale(0.75); } }
  @media (prefers-reduced-motion: reduce) {
    .pulse { animation: none; }
  }
</style>
