<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { openPath } from "@tauri-apps/plugin-opener";
  import { api, type BoardRecord, type BoardViewData, type Vote } from "../lib/api";
  import { app, ask, fail, openPreview, refreshBoards, refreshSessions, showSession, toast } from "../lib/state.svelte";
  import { botColor, fileLinks, kindClass, KIND_LABEL, time, ago } from "../lib/util";
  import { findLatestUsage, inferModel, inferTask, limitTone, usageHistory } from "../lib/usage";
  import { onAction } from "../lib/keys";
  import { appendPaths, pasteImages } from "../lib/drop";
  import { loadOptionalSize, loadSize, resizeHandle } from "../lib/resize";
  import DispatchPanel from "../components/DispatchPanel.svelte";
  import BoardSettings from "../components/BoardSettings.svelte";
  import AgentCard from "../components/AgentCard.svelte";
  import SlideDrawer from "../components/SlideDrawer.svelte";

  type KindFilter = "all" | "attn" | "done" | "work";
  type AsideTab = "all" | "dispatch" | "needs";

  let settingsMode: "edit" | "sub" | null = $state(null);
  let data = $state<BoardViewData | null>(null);
  let day = $state("");
  let filter = $state("");
  let onlyBot = $state("");
  let kindFilter: KindFilter = $state("all");
  let message = $state("");
  let replyTo: BoardRecord | null = $state(null);
  let rateFor: BoardRecord | null = $state(null);
  let rateScore = $state(0);
  let rateComment = $state("");
  let answers: Record<string, string> = $state({});
  let declineWhy: Record<string, string> = $state({});
  let logEl: HTMLDivElement | undefined = $state();
  let msgEl: HTMLTextAreaElement | undefined = $state();
  let filterEl: HTMLInputElement | undefined = $state();
  let stick = true;
  let scrolledUp = $state(false);
  let loadedFor = "";

  // Resizable panel sizes (persisted in localStorage)
  const DISPATCH_KEY = "dispatch";
  const DISPATCH_DEFAULT = 410;
  const DISPATCH_MIN = 280;
  const DISPATCH_MAX = 720;
  const AGENTS_KEY = "agents";
  const AGENTS_MIN = 84;
  const AGENTS_MAX = 560;

  let dispatchWidth = $state(loadSize(DISPATCH_KEY, DISPATCH_DEFAULT, DISPATCH_MIN, DISPATCH_MAX));
  let agentsHeight: number | null = $state(loadOptionalSize(AGENTS_KEY, AGENTS_MIN, AGENTS_MAX));
  let boardEl: HTMLDivElement | undefined = $state();
  let leftEl: HTMLDivElement | undefined = $state();
  let agentsWrapEl: HTMLElement | undefined = $state();

  // Modern UI layout & slide-in drawer states
  let agentsCollapsed = $state(false);
  let rightPanelOpen = $state(true);
  let asideTab: AsideTab = $state("all");
  let inspectAgentCode: string | null = $state(null);
  let inspectRec: BoardRecord | null = $state(null);
  let drawerReply = $state("");
  let showBoardInfo = $state(false);

  let resolved = $state<Record<string, string>>({});
  function existingLinks(text: string) {
    return [...new Set(fileLinks(text).map(path => resolved[path]).filter(Boolean))];
  }
  $effect(() => {
    const board = app.board;
    const paths = [...new Set(data?.records.flatMap(r => fileLinks(r.text)) ?? [])];
    let current = true;
    if (board && paths.length) {
      api.resolveBoardLinks(board, paths).then(result => {
        if (current) resolved = result;
      }).catch(fail);
    } else resolved = {};
    return () => { current = false; };
  });

  async function load() {
    const name = app.board;
    if (!name) { data = null; return; }
    try {
      const keepDay = loadedFor === name && day && data && day !== data.days[data.days.length - 1] ? day : undefined;
      const before = loadedFor === name ? (data?.records.length ?? 0) : -1;
      const d = await api.boardView(name, keepDay);
      if (app.board !== name) return;
      data = d;
      day = d.day;
      loadedFor = name;
      if (before === -1 || (stick && d.records.length !== before)) {
        await tick();
        scrollToBottom();
      }
    } catch (e) { fail(e); }
  }

  $effect(() => { void app.board; void app.boardsTick; untrack(() => load()); });

  // Close drawers when switching boards
  $effect(() => {
    void app.board;
    resolved = {};
    inspectAgentCode = null;
    inspectRec = null;
    showBoardInfo = false;
  });

  async function pickDay(d: string) {
    day = d;
    try {
      data = await api.boardView(app.board, d);
      stick = true;
      scrolledUp = false;
      await tick();
      scrollToBottom();
    } catch (e) { fail(e); }
  }

  function scrollToBottom(smooth = false) {
    if (!logEl) return;
    logEl.scrollTo({ top: logEl.scrollHeight, behavior: smooth ? "smooth" : "auto" });
    stick = true;
    scrolledUp = false;
  }

  function onScroll() {
    if (!logEl) return;
    stick = logEl.scrollHeight - logEl.scrollTop - logEl.clientHeight < 48;
    scrolledUp = !stick && records.length > 0;
  }

  function matchesKind(kind: string, k: KindFilter): boolean {
    if (k === "all") return true;
    if (k === "attn") return ["Q", "VP", "TI", "RQ", "OUT"].includes(kind);
    if (k === "done") return ["DN", "RS"].includes(kind);
    return ["WK", "N", "H"].includes(kind);
  }

  const records = $derived.by(() => {
    if (!data) return [];
    const f = filter.trim().toLowerCase();
    return data.records.filter(
      (r) =>
        (!onlyBot || r.bot === onlyBot) &&
        matchesKind(r.kind, kindFilter) &&
        (!f || r.text.toLowerCase().includes(f) || r.id.toLowerCase().includes(f) || (KIND_LABEL[r.kind] ?? "").toLowerCase().includes(f)),
    );
  });

  const name = (code: string) =>
    data?.roster.members.find((m) => m.code === code)?.name ??
    (code === "hu" ? data?.roster.human_name ?? "you" : code);

  async function send() {
    const text = message.trim();
    if (!text) return;
    try {
      if (replyTo) await api.post(app.board, "reply", replyTo.id, text);
      else await api.post(app.board, "message", null, text);
      message = "";
      replyTo = null;
      stick = true;
      await refreshBoards();
    } catch (e) { fail(e); }
  }

  async function sendDrawerReply() {
    const text = drawerReply.trim();
    if (!text || !inspectRec) return;
    try {
      await api.post(app.board, "reply", inspectRec.id, text);
      drawerReply = "";
      toast("Reply posted.", "ok");
      await refreshBoards();
    } catch (e) { fail(e); }
  }

  async function answer(id: string) {
    try { await api.post(app.board, "answer", id, answers[id] ?? ""); answers[id] = ""; await refreshBoards(); } catch (e) { fail(e); }
  }
  async function resolve(v: Vote, opt: string) {
    if (!(await ask(`Decide "${v.q}" as ${opt}? The board un-pauses.`, { yes: `Decide: ${opt}`, no: "Cancel" }))) return;
    try { await api.post(app.board, "resolve", v.id, opt); toast(`Decided: ${opt}`, "ok"); await refreshBoards(); } catch (e) { fail(e); }
  }
  async function run(id: string) {
    try { const o = await api.runRequest(app.board, id); toast(o.detail, "ok"); } catch (e) { fail(e); }
  }
  async function decline(id: string) {
    const why = (declineWhy[id] ?? "").trim() || "not now";
    try { await api.post(app.board, "runreq-reply", id, `declined: ${why}`); await refreshBoards(); } catch (e) { fail(e); }
  }
  async function markOut(agent: string) {
    if (!(await ask(`Mark ${agent} as out (no tokens left)? Others will take over its open work.`, { yes: "Mark out", no: "Cancel" }))) return;
    try { await api.post(app.board, "out", agent, ""); await refreshBoards(); } catch (e) { fail(e); }
  }
  async function cancelPlan() {
    if (!(await ask("Cancel the waiting team plan? Workers will not be started.", { yes: "Cancel the plan", no: "Keep it" }))) return;
    try { await api.cancelPlan(app.board); } catch (e) { fail(e); }
  }
  async function sendRating() {
    if (!rateFor || !rateScore) return;
    try {
      await api.rate(app.board, rateFor.id, rateScore, rateComment);
      toast(`Rated ${rateScore}/10`, "ok");
      rateFor = null;
      rateScore = 0;
      rateComment = "";
      await refreshBoards();
    } catch (e) { fail(e); }
  }

  function reducedMotion() {
    return typeof window !== "undefined" && window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  function flashEl(el: HTMLElement) {
    el.scrollIntoView({ block: "center", behavior: reducedMotion() ? "auto" : "smooth" });
    el.classList.add("flash");
    setTimeout(() => el.classList.remove("flash"), 1600);
  }

  function jump(ref: string) {
    const targetId = ref.includes(".") ? ref : `${data?.records[0]?.id.split(".")[0]}.${ref}`;
    const el = document.getElementById(`rec-${targetId}`);
    if (el) flashEl(el);
  }

  $effect(() => {
    const target = app.focusTarget;
    if (!target || !data || data.summary.name !== target.board) return;
    untrack(() => {
      app.focusTarget = null;
      if (target.kind === "record") {
        if (target.id) tick().then(() => jump(target.id!));
        return;
      }
      rightPanelOpen = true;
      if (attentionCount > 0) asideTab = "needs";
      tick().then(() => {
        const exact = target.id ? document.getElementById(`need-${target.kind}-${target.id}`) : null;
        const byKind = exact ?? (document.querySelector(`[data-need-kind="${target.kind}"]`) as HTMLElement | null);
        const fallback = byKind ?? (document.querySelector(".right-aside .card.attn") as HTMLElement | null);
        if (fallback) {
          flashEl(fallback);
          if (target.kind === "question") {
            const inp = fallback.querySelector("input");
            if (inp instanceof HTMLInputElement) inp.focus();
          }
        }
      });
    });
  });
  const fullRef = (r: BoardRecord) => (r.ref === "-" ? "" : r.ref.includes(".") ? r.ref : `${r.id.split(".")[0]}.${r.ref}`);

  function onRecClick(r: BoardRecord, e: MouseEvent) {
    const target = e.target as HTMLElement | null;
    if (target?.closest("button, a, input")) return;
    if (window.getSelection()?.toString()) return;
    inspectRec = r;
    drawerReply = "";
  }

  function copyText(text: string) {
    navigator.clipboard.writeText(text).then(() => toast("Copied to clipboard.", "ok")).catch(fail);
  }

  onMount(() => {
    const offs = [
      onAction("message.focus", () => msgEl?.focus()),
      onAction("log.search", () => filterEl?.focus()),
      onAction("preview.latest", () => {
        const recs = data?.records ?? [];
        for (let i = recs.length - 1; i >= 0; i--) {
          const l = existingLinks(recs[i].text);
          if (l.length) { openPreview(l[0], app.board, recs[i].id); return; }
        }
        toast("No linked files on this day.");
      }),
    ];
    return () => offs.forEach((f) => f());
  });

  const sessionOf = (agent: string) => app.sessions.find((x) => x.board === app.board && x.agent === agent && x.alive);

  async function openShell(cwd: string, board: string) {
    try {
      const sess = await api.ptyShell(cwd, board);
      await refreshSessions();
      showSession(sess.id);
    } catch (e) { fail(e); }
  }

  const visibleAgents = $derived(data?.summary.agents.filter((a) => a.state !== "absent") ?? []);
  const activeAgentCount = $derived(visibleAgents.filter((a) => a.state === "here" || a.state === "listening").length);

  const urgentVotes = $derived(data?.votes.filter((v) => v.status === "TIE" || v.status === "NEEDS-HUMAN") ?? []);
  const humanQuestions = $derived(data?.questions.filter((q) => q.for_human) ?? []);
  const attentionCount = $derived(urgentVotes.length + humanQuestions.length + (data?.run_requests.length ?? 0));
  const openVotes = $derived(data?.votes.filter((v) => v.status === "OPEN") ?? []);
  const agentQuestions = $derived(data?.questions.filter((q) => !q.for_human) ?? []);

  const inspectedAgent = $derived(inspectAgentCode ? data?.summary.agents.find((a) => a.code === inspectAgentCode) ?? null : null);
  const inspectedUsage = $derived(inspectedAgent && data ? findLatestUsage(inspectedAgent, data.records) : null);
  const inspectedModel = $derived(inspectedAgent && data ? inferModel(inspectedAgent, inspectedUsage, data.records, app.settings) : null);
  const inspectedUsageList = $derived(inspectedAgent && data ? usageHistory(inspectedAgent.code, data.records) : []);
  const inspectedRecent = $derived(
    inspectedAgent && data ? data.records.filter((r) => r.bot === inspectedAgent.code).slice(-15).reverse() : [],
  );

  const inspectedParent = $derived.by(() => {
    if (!inspectRec || !data) return null;
    const ref = fullRef(inspectRec);
    return ref ? data.records.find((r) => r.id === ref) ?? null : null;
  });
  const inspectedReplies = $derived.by(() => {
    if (!inspectRec || !data) return [];
    return data.records.filter((r) => fullRef(r) === inspectRec!.id);
  });

  const STATE_COLORS: Record<string, string> = {
    here: "var(--c-green)",
    listening: "var(--c-teal)",
    done: "var(--c-blue)",
    quiet: "var(--c-yellow)",
    out: "var(--c-red)",
    left: "var(--muted)",
    away: "var(--muted)",
    absent: "var(--line)",
  };
</script>

{#if !app.boards.length}
  <div class="page">
    <h1>No boards yet</h1>
    <p class="lead">A board is a shared log for one project: agents post what they are doing, ask questions and vote, and you watch and answer here. Make one for a project folder with <b>+ New board</b> in the sidebar, or try the demo in <a href="#help" onclick={() => (app.view = "help")}>Getting started</a>.</p>
  </div>
{:else if data}
  {@const s = data.summary}
  <div class="board" class:panel-hidden={!rightPanelOpen} bind:this={boardEl} style:--dispatch-w="{dispatchWidth}px">
    <div class="left" bind:this={leftEl}>
      <header class="board-head">
        <div class="grow minw0">
          <div class="row wrap">
            <h1 class="row">{s.name} {#if s.paused}<span class="chip warn">paused: a vote needs you</span>{/if}</h1>
            <div class="row wrap right head-actions">
              <button class="outline small" onclick={() => openShell(s.project || s.dir, s.name)}>Shell</button>
              <button class="outline small" onclick={() => (settingsMode = "edit")}>Board settings</button>
              {#if !s.config.parent}
                <button class="outline small" onclick={() => (settingsMode = "sub")} title="A board for one kind of work in this project, with its own skills">+ Sub-board</button>
              {/if}
              <button class="outline small" onclick={() => (showBoardInfo = true)}>Board info ›</button>
              <button
                class="outline small"
                class:alert-btn={attentionCount > 0 && !rightPanelOpen}
                onclick={() => (rightPanelOpen = !rightPanelOpen)}
                title={rightPanelOpen ? "Collapse right dispatch & alerts panel" : "Show dispatch & alerts panel"}
              >
                {rightPanelOpen ? "Hide panel ›" : `‹ Dispatch & Alerts${attentionCount ? ` (${attentionCount})` : ""}`}
              </button>
            </div>
          </div>

          {#if s.config.parent || s.config.description || app.boards.some((x) => x.config.parent === s.name)}
            <div class="small row wrap subline">
              {#if s.config.parent}
                <span class="muted">Sub-board of</span>
                <button class="outline small" onclick={() => (app.board = s.config.parent)}>{s.config.parent}</button>
              {/if}
              {#if s.config.description}<span class="muted">{s.config.description}</span>{/if}
              {#if s.config.skills.length}<span class="chip tiny" title="Attached to every task sent to this board">skills: {s.config.skills.join(", ")}</span>{/if}
              {#each app.boards.filter((x) => x.config.parent === s.name) as c}
                <button class="chip tiny subchip" onclick={() => (app.board = c.name)} title={c.config.description}>↳ {c.name.slice(s.name.length + 1)}</button>
              {/each}
            </div>
          {/if}

          <div class="small row wrap pathline">
            {#if s.project}
              <button class="ghost small linkish ellipsis" onclick={() => openPath(s.project).catch(fail)} title="Open project folder: {s.project}">📁 {s.project}</button>
            {:else}
              <span class="muted">No project folder set in PROJECT.md</span>
            {/if}
            <button class="ghost small" onclick={() => openPreview(`${s.dir}${s.dir.includes("\\") ? "\\" : "/"}PROJECT.md`, s.name)}>PROJECT.md</button>
          </div>
        </div>
      </header>

      {#if s.plan}
        <div class="banner row wrap">
          <span class="grow"><b>Team plan:</b> {s.plan}. Workers start when the head posts <code>ready</code>.</span>
          <button class="outline small" onclick={cancelPlan}>Cancel plan</button>
        </div>
      {/if}

      <section
        class="agents-wrap"
        bind:this={agentsWrapEl}
        class:sized={!agentsCollapsed && agentsHeight !== null}
        style:height={!agentsCollapsed && agentsHeight !== null ? `${agentsHeight}px` : undefined}
      >
        <div class="agents-bar">
          <span class="section-title" style="margin: 0">
            Agents · {visibleAgents.length ? `${activeAgentCount} active / ${visibleAgents.length}` : "none this week"}
          </span>
          {#if agentsCollapsed && visibleAgents.length}
            <div class="row wrap grow">
              {#each visibleAgents as a (a.code)}
                {@const u = findLatestUsage(a, data.records)}
                <button class="outline small mini-agent" onclick={() => (inspectAgentCode = a.code)}>
                  <span class="dot" style:background={STATE_COLORS[a.state] ?? "var(--muted)"}></span>
                  <span style:color={botColor(a.code)}>{a.name}</span>
                  {#if u?.limitLeft != null}
                    <span class="tnum {limitTone(u.limitLeft)}">5h:{u.limitLeft}%</span>
                  {/if}
                  {#if u?.weekLeft != null}
                    <span class="tnum {limitTone(u.weekLeft)}">7d:{u.weekLeft}%</span>
                  {/if}
                </button>
              {/each}
            </div>
          {/if}
          {#if visibleAgents.length}
            <button class="outline small right" onclick={() => (agentsCollapsed = !agentsCollapsed)}>
              {agentsCollapsed ? "▾ Expand cards" : "▴ Collapse"}
            </button>
          {/if}
        </div>

        {#if !agentsCollapsed}
          <div class="agents">
            {#each visibleAgents as a (a.code)}
              {@const sess = sessionOf(a.name)}
              {@const u = findLatestUsage(a, data.records)}
              {@const m = inferModel(a, u, data.records, app.settings)}
              {@const t = inferTask(a, data.records)}
              <AgentCard
                agent={a}
                session={sess}
                usage={u}
                modelName={m}
                taskLine={t}
                oninspect={() => (inspectAgentCode = a.code)}
                onterminal={(id) => showSession(id)}
                onmarkout={(nm) => markOut(nm)}
              />
            {:else}
              <div class="muted small empty-agents">No agents active on this board this week. Dispatch a task to start one.</div>
            {/each}
          </div>
        {/if}
      </section>

      {#if !agentsCollapsed}
        <div
          class="resize-handle row"
          role="separator"
          aria-orientation="horizontal"
          aria-label="Resize agents area"
          aria-valuemin={AGENTS_MIN}
          aria-valuemax={AGENTS_MAX}
          aria-valuenow={agentsHeight ?? Math.round(agentsWrapEl?.getBoundingClientRect().height ?? 200)}
          title="Drag to resize agents area · Double-click to auto-fit"
          use:resizeHandle={{
            key: AGENTS_KEY,
            axis: "y",
            dir: 1,
            get: () => agentsHeight ?? Math.round(agentsWrapEl?.getBoundingClientRect().height ?? 200),
            set: (v) => (agentsHeight = v),
            fallback: 0,
            onReset: () => (agentsHeight = null),
            min: AGENTS_MIN,
            max: () => Math.min(AGENTS_MAX, Math.max(AGENTS_MIN, (leftEl?.clientHeight ?? 650) - 240)),
          }}
        ></div>
      {/if}

      <div class="logbar col" class:has-handle={!agentsCollapsed}>
        <div class="row wrap">
          <select value={day} onchange={(e) => pickDay((e.target as HTMLSelectElement).value)} title="Day">
            {#each [...new Set([...data.days, data.today])].sort().reverse() as d}
              <option value={d}>{d === data.today ? `today (${d})` : d}</option>
            {/each}
          </select>
          <input class="grow" bind:this={filterEl} bind:value={filter} placeholder="Filter log (text, id, kind)…" />
          {#if filter || onlyBot || kindFilter !== "all"}
            <button class="outline small" onclick={() => { filter = ""; onlyBot = ""; kindFilter = "all"; }}>Reset</button>
          {/if}
          <div class="row bots">
            <button class="small pillbtn" class:on={!onlyBot} onclick={() => (onlyBot = "")}>all</button>
            {#each data.roster.members.filter((m) => data!.records.some((r) => r.bot === m.code)) as m}
              <button
                class="small pillbtn"
                class:on={onlyBot === m.code}
                style:color={botColor(m.code)}
                onclick={() => (onlyBot = onlyBot === m.code ? "" : m.code)}
              >{m.name}</button>
            {/each}
            <button
              class="small pillbtn"
              class:on={onlyBot === "hu"}
              style:color={botColor("hu")}
              onclick={() => (onlyBot = onlyBot === "hu" ? "" : "hu")}
            >you</button>
          </div>
        </div>
        <div class="row wrap kindbar">
          <span class="tiny muted">Show:</span>
          <button class="small pillbtn" class:on={kindFilter === "all"} onclick={() => (kindFilter = "all")}>All ({data.records.length})</button>
          <button class="small pillbtn" class:on={kindFilter === "attn"} onclick={() => (kindFilter = "attn")}>Attention</button>
          <button class="small pillbtn" class:on={kindFilter === "done"} onclick={() => (kindFilter = "done")}>Done</button>
          <button class="small pillbtn" class:on={kindFilter === "work"} onclick={() => (kindFilter = "work")}>Work & Notes</button>
        </div>
      </div>

      <div class="log-stage">
        <div class="log" bind:this={logEl} onscroll={onScroll}>
          {#each records as r (r.id)}
            {@const links = existingLinks(r.text)}
            <div class="rec {kindClass(r.kind)}" id="rec-{r.id}" role="presentation" onclick={(e) => onRecClick(r, e)}>
              <span class="t mono muted tnum" title="{r.id} · {r.day}">{time(r.ts)}</span>
              <span class="who" style:color={botColor(r.bot)}>{name(r.bot)}</span>
              <span class="kind">{KIND_LABEL[r.kind] ?? r.kind}</span>
              <span class="text">
                {#if fullRef(r)}<button class="ref" onclick={() => jump(fullRef(r))} title="Go to {fullRef(r)}">↪ {fullRef(r)}</button>{/if}
                {r.text}
                {#each links as l}
                  <button class="chip filechip" onclick={() => openPreview(l, app.board, r.id)} title={l}>📄 {l.split(/[\\/]/).pop()}</button>
                {/each}
              </span>
              <span class="acts">
                <span class="mono tiny muted tnum">{r.id}</span>
                <button class="outline small" onclick={() => { inspectRec = r; drawerReply = ""; }}>inspect</button>
                <button class="outline small" onclick={() => { replyTo = r; msgEl?.focus(); }}>reply</button>
                {#if r.kind === "DN"}<button class="outline small" onclick={() => { rateFor = r; rateScore = 0; }}>rate</button>{/if}
              </span>
            </div>
          {:else}
            <div class="empty">{filter || onlyBot || kindFilter !== "all" ? "Nothing matches the filter." : "Nothing posted on this day yet."}</div>
          {/each}
        </div>

        {#if scrolledUp}
          <button class="outline small jump-latest" onclick={() => scrollToBottom(true)}>↓ Jump to latest</button>
        {/if}
      </div>

      <div class="compose">
        {#if replyTo}
          <div class="replying small row">
            <span class="grow ellipsis">Replying to <b>{replyTo.id}</b> ({name(replyTo.bot)}: {replyTo.text.slice(0, 90)})</span>
            <button class="outline small" onclick={() => (replyTo = null)}>Cancel reply</button>
          </div>
        {/if}
        <div class="row">
          <textarea
            bind:this={msgEl}
            rows="2"
            bind:value={message}
            use:pasteImages={(p) => (message = appendPaths(message, p))}
            placeholder={replyTo ? "Your reply…" : "Message to the board (agents read it). Start with @name to address one."}
            onkeydown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); send(); } }}
          ></textarea>
          <button class="primary" disabled={!message.trim()} onclick={send}>{replyTo ? "Reply" : "Post"}</button>
        </div>
      </div>
    </div>

    {#if rightPanelOpen}
      <div
        class="resize-handle col"
        role="separator"
        aria-orientation="vertical"
        aria-label="Resize dispatch panel"
        aria-valuemin={DISPATCH_MIN}
        aria-valuemax={DISPATCH_MAX}
        aria-valuenow={dispatchWidth}
        title="Drag to resize dispatch panel · Double-click to reset"
        use:resizeHandle={{
          key: DISPATCH_KEY,
          axis: "x",
          dir: -1,
          get: () => dispatchWidth,
          set: (v) => (dispatchWidth = v),
          fallback: DISPATCH_DEFAULT,
          min: DISPATCH_MIN,
          max: () => Math.min(DISPATCH_MAX, Math.max(DISPATCH_MIN, (boardEl?.clientWidth ?? window.innerWidth) - 340)),
        }}
      ></div>
      <aside class="right-aside">
        <div class="aside-tabs">
          <button class="small pillbtn" class:on={asideTab === "all"} onclick={() => (asideTab = "all")}>All</button>
          <button class="small pillbtn" class:on={asideTab === "dispatch"} onclick={() => (asideTab = "dispatch")}>Dispatch</button>
          <button
            class="small pillbtn"
            class:on={asideTab === "needs"}
            class:attn-tab={attentionCount > 0}
            onclick={() => (asideTab = "needs")}
          >
            Needs you {#if attentionCount}<span class="badge">{attentionCount}</span>{/if}
          </button>
        </div>

        {#if (asideTab === "all" && attentionCount > 0) || asideTab === "needs"}
          {#if attentionCount > 0}
            <div class="section-title">Needs you ({attentionCount})</div>
          {:else if asideTab === "needs"}
            <div class="card small muted" style="margin-top: 0.6em">Nothing waiting on you right now. Open votes and agent questions appear below.</div>
          {/if}

          {#each urgentVotes as v (v.id)}
            <div class="card attn" id="need-vote-{v.id}" data-need-kind="vote">
              <div class="small muted">Vote {v.id} by {name(v.by)} · {v.status === "TIE" ? "tied" : "needs you"}: {v.why}</div>
              <div class="q">{v.q}</div>
              {#each v.pros as p}<div class="small muted">{p}</div>{/each}
              <div class="small">{v.tally.map(([o, n]) => `${o}: ${n}`).join(" · ")}</div>
              <div class="row wrap">{#each v.opts as o}<button class="outline" onclick={() => resolve(v, o)}>Decide: {o}</button>{/each}</div>
            </div>
          {/each}

          {#each humanQuestions as q (q.rec.id)}
            <div class="card attn" id="need-question-{q.rec.id}" data-need-kind="question">
              <div class="small muted">Question {q.rec.id} from {name(q.rec.bot)} · {ago(q.rec.day, q.rec.ts)}</div>
              <div class="q">{q.rec.text}</div>
              {#each existingLinks(q.rec.text) as l}
                <button class="chip filechip" onclick={() => openPreview(l, app.board, q.rec.id)}>📄 {l.split(/[\\/]/).pop()}</button>
              {/each}
              <div class="row">
                <input class="grow" bind:value={answers[q.rec.id]} use:pasteImages={(p) => (answers[q.rec.id] = appendPaths(answers[q.rec.id] ?? "", p))} placeholder="Your answer…" onkeydown={(e) => e.key === "Enter" && answer(q.rec.id)} />
                <button class="primary" onclick={() => answer(q.rec.id)} disabled={!answers[q.rec.id]?.trim()}>Answer</button>
              </div>
            </div>
          {/each}

          {#each data.run_requests as r (r.rec.id)}
            <div class="card attn" id="need-runreq-{r.rec.id}" data-need-kind="runreq">
              <div class="small muted">{name(r.rec.bot)} asks you to run · {r.rec.id}</div>
              <pre class="mono cmd">{r.cmd}</pre>
              <div class="small muted">in {r.dir}</div>
              {#if r.why}<div class="small">Why: {r.why}</div>{/if}
              <div class="row wrap">
                <button class="primary" onclick={() => run(r.rec.id)}>Run in a terminal tab</button>
                <input class="grow" bind:value={declineWhy[r.rec.id]} placeholder="reason (optional)" />
                <button class="outline" onclick={() => decline(r.rec.id)}>Decline</button>
              </div>
            </div>
          {/each}
        {/if}

        {#if asideTab === "all" || asideTab === "dispatch"}
          <DispatchPanel board={s.name} paused={s.paused} />
        {/if}

        {#if asideTab !== "dispatch"}
          {#if openVotes.length}
            <div class="section-title">Open votes ({openVotes.length})</div>
            {#each openVotes as v (v.id)}
              <div class="card">
                <div class="small muted">{v.id} by {name(v.by)}{v.due ? ` · due ${v.due.slice(11, 16)}` : ""}</div>
                <div>{v.q}</div>
                <div class="small">
                  {v.tally.map(([o, n]) => `${o}: ${n}`).join(" · ")}
                  {#if v.missing.length}<span class="muted">· waiting on {v.missing.map(name).join(", ")}</span>{/if}
                </div>
              </div>
            {/each}
          {/if}

          {#if agentQuestions.length}
            <div class="section-title">Open questions between agents ({agentQuestions.length})</div>
            {#each agentQuestions as q (q.rec.id)}
              <div class="card small">
                <span style:color={botColor(q.rec.bot)}>{name(q.rec.bot)}</span>
                <span class="muted">{q.rec.id}</span> {q.rec.text}
              </div>
            {/each}
          {/if}
        {/if}
      </aside>
    {/if}
  </div>

  {#if inspectedAgent}
    {@const sess = sessionOf(inspectedAgent.name)}
    <SlideDrawer
      title={inspectedAgent.name}
      subtitle={inspectedAgent.detail}
      width="500px"
      onclose={() => (inspectAgentCode = null)}
    >
      {#snippet headerExtra()}
        <span class="chip">{inspectedAgent.state === "listening" ? "waiting on board" : inspectedAgent.state}</span>
        {#if inspectedModel}<span class="chip mono">{inspectedModel}</span>{/if}
      {/snippet}

      <div class="row wrap">
        {#if sess}
          <button class="primary small" onclick={() => { showSession(sess.id); inspectAgentCode = null; }}>Open terminal</button>
        {/if}
        <button class="outline small" onclick={() => { onlyBot = inspectedAgent.code; inspectAgentCode = null; }}>Filter log to {inspectedAgent.name}</button>
        {#if !["out", "absent", "left", "done"].includes(inspectedAgent.state)}
          <button class="danger small" onclick={() => markOut(inspectedAgent.name)}>Mark out</button>
        {/if}
      </div>

      <div class="drawer-panel col">
        <div class="section-title" style="margin-top: 0">Plan & Context Limits</div>
        {#each [
          { label: "5-hour window limit", val: inspectedUsage?.limitLeft ?? null, extra: inspectedUsage?.limitUsed ? `task used ${inspectedUsage.limitUsed}` : "" },
          { label: "7-day weekly limit", val: inspectedUsage?.weekLeft ?? null, extra: "" },
          { label: "Context window remaining", val: inspectedUsage?.ctxLeft ?? null, extra: "" },
        ] as m}
          {@const tone = limitTone(m.val)}
          <div class="big-meter">
            <div class="row">
              <span class="small grow"><b>{m.label}</b></span>
              {#if m.extra}<span class="tiny muted">{m.extra}</span>{/if}
              <span class="small tnum {tone}">
                {m.val != null ? `${m.val}% left (${100 - m.val}% used)` : "not reported"}
              </span>
            </div>
            <div class="big-track">
              {#if m.val != null}
                <div class="big-fill {tone}" style:width="{m.val}%"></div>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      {#if inspectedUsage}
        <div class="stat-grid">
          <div class="stat-tile"><div class="tiny muted">Total tokens</div><div class="tnum stat-num">{inspectedUsage.tokens ?? "—"}</div></div>
          <div class="stat-tile"><div class="tiny muted">Fresh tokens</div><div class="tnum stat-num">{inspectedUsage.fresh ?? "—"}</div></div>
          <div class="stat-tile"><div class="tiny muted">Output tokens</div><div class="tnum stat-num">{inspectedUsage.out ?? "—"}</div></div>
          <div class="stat-tile">
            <div class="tiny muted">Code lines</div>
            <div class="tnum stat-num">
              {#if inspectedUsage.codeAdd != null && inspectedUsage.codeDel != null}
                <span style:color="var(--c-green)">+{inspectedUsage.codeAdd}</span> / <span style:color="var(--c-red)">-{inspectedUsage.codeDel}</span>
              {:else}—{/if}
            </div>
          </div>
        </div>
      {/if}

      {#if inspectedUsageList.length > 1}
        <div>
          <div class="section-title">Today's usage snapshots ({inspectedUsageList.length})</div>
          <div class="col" style="gap: 0.35em">
            {#each inspectedUsageList.slice(0, 6) as u}
              <div class="drawer-row small row wrap">
                <span class="mono muted tnum">{u.ts ? time(u.ts) : ""}</span>
                <span class="tnum">{u.tokens ?? "?"} tok</span>
                {#if u.limitLeft != null}<span class="tnum {limitTone(u.limitLeft)}">5h:{u.limitLeft}%</span>{/if}
                {#if u.weekLeft != null}<span class="tnum {limitTone(u.weekLeft)}">7d:{u.weekLeft}%</span>{/if}
                {#if u.model}<span class="mono tiny muted right">{u.model}</span>{/if}
              </div>
            {/each}
          </div>
        </div>
      {/if}

      <div>
        <div class="section-title">Recent activity ({inspectedRecent.length})</div>
        <div class="col" style="gap: 0.35em">
          {#each inspectedRecent as r (r.id)}
            <button class="outline timeline-btn" onclick={() => { const id = r.id; inspectAgentCode = null; tick().then(() => jump(id)); }}>
              <span class="mono tiny muted tnum">{time(r.ts)}</span>
              <span class="chip tiny">{KIND_LABEL[r.kind] ?? r.kind}</span>
              <span class="grow ellipsis" style="text-align: left">{r.text}</span>
            </button>
          {:else}
            <div class="small muted">No records on this day yet.</div>
          {/each}
        </div>
      </div>
    </SlideDrawer>
  {/if}

  {#if inspectRec}
    <SlideDrawer
      title="{name(inspectRec.bot)} · {KIND_LABEL[inspectRec.kind] ?? inspectRec.kind}"
      subtitle="{inspectRec.id} · {inspectRec.day} {time(inspectRec.ts)} ({ago(inspectRec.day, inspectRec.ts)})"
      width="520px"
      onclose={() => (inspectRec = null)}
    >
      {#if inspectedParent}
        <div class="drawer-panel col">
          <div class="row">
            <span class="tiny muted grow">In reply to <b>{inspectedParent.id}</b> ({name(inspectedParent.bot)})</span>
            <button class="outline small" onclick={() => { inspectRec = inspectedParent; }}>Inspect parent</button>
          </div>
          <div class="small muted">{inspectedParent.text}</div>
        </div>
      {/if}

      <div class="drawer-panel col">
        <div class="row">
          <span class="section-title grow" style="margin: 0">Message</span>
          <button class="outline small" onclick={() => copyText(inspectRec!.text)}>Copy text</button>
        </div>
        <div class="rec-full">{inspectRec.text}</div>
        {#if existingLinks(inspectRec.text).length}
          <div class="row wrap">
            {#each existingLinks(inspectRec.text) as l}
              <button class="chip filechip" onclick={() => openPreview(l, app.board, inspectRec!.id)} title={l}>📄 {l.split(/[\\/]/).pop()}</button>
            {/each}
          </div>
        {/if}
      </div>

      <div>
        <div class="section-title">Thread replies ({inspectedReplies.length})</div>
        <div class="col" style="gap: 0.45em">
          {#each inspectedReplies as rep (rep.id)}
            <div class="drawer-panel col" style="gap: 0.25em">
              <div class="row small">
                <b style:color={botColor(rep.bot)}>{name(rep.bot)}</b>
                <span class="chip tiny">{KIND_LABEL[rep.kind] ?? rep.kind}</span>
                <span class="mono tiny muted right tnum">{rep.id} · {time(rep.ts)}</span>
              </div>
              <div class="small" style="white-space: pre-wrap; word-break: break-word">{rep.text}</div>
            </div>
          {:else}
            <div class="small muted">No replies to this record yet.</div>
          {/each}
        </div>
      </div>

      <div class="col">
        <div class="section-title" style="margin-bottom: 0">Quick reply</div>
        <textarea rows="3" bind:value={drawerReply} use:pasteImages={(p) => (drawerReply = appendPaths(drawerReply, p))} placeholder="Write a reply to {inspectRec.id}…"></textarea>
        <div class="row">
          <button class="primary" disabled={!drawerReply.trim()} onclick={sendDrawerReply}>Send reply</button>
          {#if inspectRec.kind === "DN"}
            <button class="outline" onclick={() => { rateFor = inspectRec; rateScore = 0; inspectRec = null; }}>Rate work (1-10)</button>
          {/if}
          <button class="outline right" onclick={() => { const id = inspectRec!.id; inspectRec = null; tick().then(() => jump(id)); }}>Locate in log</button>
        </div>
      </div>
    </SlideDrawer>
  {/if}

  {#if showBoardInfo}
    <SlideDrawer
      title="{s.name} · Board info"
      subtitle={s.config.description || "Board configuration, folders and legend"}
      width="460px"
      onclose={() => (showBoardInfo = false)}
    >
      <div class="drawer-panel col">
        <div class="section-title" style="margin-top: 0">Today's Snapshot</div>
        <div class="stat-grid">
          <div class="stat-tile"><div class="tiny muted">Records ({day})</div><div class="tnum stat-num">{data.records.length}</div></div>
          <div class="stat-tile"><div class="tiny muted">Visible agents</div><div class="tnum stat-num">{visibleAgents.length}</div></div>
          <div class="stat-tile"><div class="tiny muted">Needs you</div><div class="tnum stat-num">{attentionCount}</div></div>
          <div class="stat-tile"><div class="tiny muted">Open votes</div><div class="tnum stat-num">{openVotes.length}</div></div>
        </div>
      </div>

      <div class="drawer-panel col">
        <div class="section-title" style="margin-top: 0">Folders & Tools</div>
        <div class="small muted">Project folder: <span class="mono">{s.project || "not set"}</span></div>
        <div class="small muted">Board folder: <span class="mono">{s.dir}</span></div>
        <div class="row wrap">
          {#if s.project}<button class="outline small" onclick={() => openPath(s.project).catch(fail)}>Open project folder</button>{/if}
          <button class="outline small" onclick={() => openPath(s.dir).catch(fail)}>Open board folder</button>
          <button class="outline small" onclick={() => openPreview(`${s.dir}${s.dir.includes("\\") ? "\\" : "/"}PROJECT.md`, s.name)}>View PROJECT.md</button>
          <button class="outline small" onclick={() => api.ptyShell(s.project || s.dir, s.name).catch(fail)}>Shell tab</button>
          <button class="outline small" onclick={() => api.openOsTerminal(s.project || s.dir).catch(fail)}>OS terminal</button>
          <button class="outline small" onclick={() => { showBoardInfo = false; settingsMode = "edit"; }}>Edit board settings</button>
        </div>
      </div>

      {#if s.config.skills.length || s.config.notes.length || s.config.parent || app.boards.some((x) => x.config.parent === s.name)}
        <div class="drawer-panel col">
          <div class="section-title" style="margin-top: 0">Attached Defaults & Hierarchy</div>
          {#if s.config.parent}
            <div class="row small">
              <span class="muted">Parent board:</span>
              <button class="outline small" onclick={() => { app.board = s.config.parent; showBoardInfo = false; }}>{s.config.parent}</button>
            </div>
          {/if}
          {#if app.boards.some((x) => x.config.parent === s.name)}
            <div class="row wrap small">
              <span class="muted">Sub-boards:</span>
              {#each app.boards.filter((x) => x.config.parent === s.name) as c}
                <button class="outline small" onclick={() => { app.board = c.name; showBoardInfo = false; }}>{c.name}</button>
              {/each}
            </div>
          {/if}
          {#if s.config.skills.length}
            <div class="row wrap small">
              <span class="muted">Skills:</span>
              {#each s.config.skills as sk}<span class="chip tiny">{sk}</span>{/each}
            </div>
          {/if}
          {#if s.config.notes.length}
            <div class="row wrap small">
              <span class="muted">Notes:</span>
              {#each s.config.notes as nt}<span class="chip tiny">{nt.split(/[\\/]/).pop()}</span>{/each}
            </div>
          {/if}
        </div>
      {/if}

      <div class="drawer-panel col">
        <div class="section-title" style="margin-top: 0">Agent Status Legend</div>
        <div class="legend-grid small">
          {#each [
            ["here", "Active recently (<20 min)"],
            ["listening", "Waiting on the board"],
            ["done", "Finished current task"],
            ["quiet", "Silent 20+ min (may be idle)"],
            ["out", "Out of tokens / quota"],
            ["left", "Left session (bye)"],
          ] as [st, desc]}
            <div class="row"><span class="dot" style:background={STATE_COLORS[st]}></span><span>{desc}</span></div>
          {/each}
        </div>
      </div>
    </SlideDrawer>
  {/if}

  {#if settingsMode}<BoardSettings board={s} mode={settingsMode} onclose={() => (settingsMode = null)} />{/if}

  {#if rateFor}
    <div class="modal-back" role="presentation" onclick={() => (rateFor = null)}>
      <div class="modal" style="width: 520px" role="dialog" aria-label="Rate" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (rateFor = null)}>
        <header><h2 class="grow">Rate {name(rateFor.bot)}'s work</h2></header>
        <div class="body">
          <p class="small muted">{rateFor.text}</p>
          <div class="row wrap">{#each Array.from({ length: 10 }, (_, i) => i + 1) as n}<button class:primary={rateScore === n} onclick={() => (rateScore = n)}>{n}</button>{/each}</div>
          <p class="tiny muted">Ratings feed the track record: heads use them to give each agent the work it does best.</p>
          <input style="width: 100%" bind:value={rateComment} placeholder="Comment (optional)" />
        </div>
        <footer><button onclick={() => (rateFor = null)}>Cancel</button><button class="primary" disabled={!rateScore} onclick={sendRating}>Save rating</button></footer>
      </div>
    </div>
  {/if}
{/if}

<style>
  .board { display: grid; grid-template-columns: minmax(300px, 1fr) 7px var(--dispatch-w, 410px); height: 100%; min-height: 0; }
  .board.panel-hidden { grid-template-columns: 1fr; }
  .left { display: flex; flex-direction: column; min-height: 0; min-width: 0; }
  .minw0 { min-width: 0; }
  .board-head { display: flex; padding: 0.75em 1em 0.45em; gap: 0.8em; }
  .board-head h1 { margin: 0; }
  .head-actions { gap: 0.35em; }
  .alert-btn {
    border-color: color-mix(in srgb, var(--c-yellow) 75%, var(--line));
    background: var(--attn-bg);
    color: var(--text);
    font-weight: 600;
  }
  .linkish { color: var(--accent); padding-left: 0.2em; max-width: 420px; }
  .subline { gap: 0.4em; margin: 0.25em 0 0.15em; }
  .pathline { gap: 0.4em; margin-top: 0.15em; }
  .subchip { cursor: pointer; }
  .banner { margin: 0 1em 0.55em; padding: 0.5em 0.85em; border-radius: var(--radius-sm); background: var(--attn-bg); border: 1px solid color-mix(in srgb, var(--c-yellow) 55%, var(--line)); }

  .agents-wrap { padding: 0 1em 0.65em; flex: none; }
  .agents-wrap.sized { display: flex; flex-direction: column; overflow: hidden; padding-bottom: 0.45em; }
  .agents-bar { display: flex; align-items: center; gap: 0.5em; margin-bottom: 0.45em; flex-wrap: wrap; flex: none; }
  .mini-agent { display: inline-flex; align-items: center; gap: 0.38em; }
  .mini-agent .ok { color: var(--c-green); }
  .mini-agent .warn { color: var(--c-yellow); }
  .mini-agent .bad { color: var(--c-red); }
  .agents { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(245px, 100%), 1fr)); gap: 0.65em; align-content: start; max-height: 44vh; overflow-y: auto; }
  .agents-wrap.sized .agents { flex: 1; min-height: 0; max-height: none; overflow-y: auto; padding-right: 2px; }
  .empty-agents { padding: 0.4em 0; }

  .logbar { padding: 0.45em 1em; border-top: 1px solid var(--line); border-bottom: 1px solid var(--line); background: var(--bg2); gap: 0.4em; }
  .logbar.has-handle { border-top: 0; }
  .bots, .kindbar { gap: 0.3em; flex-wrap: wrap; }
  .pillbtn {
    background: var(--panel);
    border: 1px solid var(--line);
    color: var(--muted);
    border-radius: 999px;
    padding: 0.12em 0.65em;
  }
  .pillbtn:hover { border-color: var(--line-strong); color: var(--text); }
  .pillbtn.on { border-color: var(--accent); background: var(--accent-soft); color: var(--text); font-weight: 600; }
  .pillbtn.attn-tab { border-color: color-mix(in srgb, var(--c-yellow) 65%, var(--line)); }

  .log-stage { position: relative; flex: 1; min-height: 0; display: flex; flex-direction: column; }
  .log { flex: 1; overflow-y: auto; padding: 0.35em 0; min-height: 0; }
  .jump-latest {
    position: absolute;
    right: 18px;
    bottom: 12px;
    z-index: 10;
    border-radius: 999px;
    box-shadow: var(--shadow);
    background: var(--panel);
    border-color: var(--accent);
    font-weight: 600;
  }
  .rec { position: relative; display: grid; grid-template-columns: 3.4em 6.5em 6.2em minmax(0, 1fr); gap: 0.5em; padding: 0.28em 1em; align-items: baseline; border-left: 3px solid transparent; cursor: pointer; }
  .rec:hover { background: var(--panel); }
  .rec:hover .acts { visibility: visible; }
  .rec.k-attn { border-left-color: var(--c-yellow); }
  .rec.k-good { border-left-color: var(--c-green); }
  .rec.k-bad { border-left-color: var(--c-red); }
  .rec.k-human { background: color-mix(in srgb, var(--c-yellow) 8%, transparent); }
  .rec.k-quiet .text { color: var(--muted); }
  .rec:global(.flash) { background: var(--attn-bg); }
  .who { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .kind { color: var(--muted); font-size: 0.86em; }
  .text { white-space: pre-wrap; word-break: break-word; }
  .ref { background: none; border: none; padding: 0 0.3em 0 0; color: var(--accent); font-size: 0.86em; box-shadow: none; }
  /* Floats over the row on hover, so the text can use the full width. */
  .acts { visibility: hidden; position: absolute; right: 0.5em; top: 0.1em; display: flex; gap: 0.25em; align-items: center; background: var(--panel); border-radius: var(--radius-sm); padding: 0 0.2em; }
  .filechip { margin-left: 0.3em; cursor: pointer; }
  .compose { padding: 0.6em 1em; border-top: 1px solid var(--line); background: var(--bg2); }
  .replying { margin-bottom: 0.4em; color: var(--muted); }

  .right-aside { overflow-y: auto; padding: 0.8em; min-height: 0; min-width: 0; background: var(--bg); }
  .aside-tabs { display: flex; gap: 0.35em; margin-bottom: 0.65em; flex-wrap: wrap; }
  .card.attn { border-color: color-mix(in srgb, var(--c-yellow) 60%, var(--line)); background: color-mix(in srgb, var(--attn-bg) 55%, var(--panel)); transition: box-shadow 180ms ease, border-color 180ms ease; }
  .card.attn:global(.flash) { border-color: var(--accent); box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 45%, transparent); }
  .card .q { margin: 0.3em 0; font-weight: 600; white-space: pre-wrap; }
  .card .row { margin-top: 0.4em; }
  .cmd { background: var(--bg2); border: 1px solid var(--line); padding: 0.45em 0.65em; border-radius: 6px; margin: 0.3em 0; }

  .drawer-panel {
    background: var(--bg2);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    padding: 0.8em 0.9em;
  }
  .drawer-row {
    padding: 0.38em 0.55em;
    border-radius: 6px;
    background: var(--bg2);
    border: 1px solid var(--line);
  }
  .big-meter { display: flex; flex-direction: column; gap: 0.28em; }
  .big-meter .ok { color: var(--c-green); font-weight: 600; }
  .big-meter .warn { color: var(--c-yellow); font-weight: 600; }
  .big-meter .bad { color: var(--c-red); font-weight: 600; }
  .big-meter .unknown { color: var(--muted); }
  .big-track { height: 9px; border-radius: 999px; background: var(--panel3); overflow: hidden; }
  .big-fill { height: 100%; border-radius: 999px; transition: width 240ms var(--ease); }
  .big-fill.ok { background: var(--c-green-fill); }
  .big-fill.warn { background: var(--c-yellow-fill); }
  .big-fill.bad { background: var(--c-red-fill); }

  .stat-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 0.5em; }
  .stat-tile { background: var(--bg2); border: 1px solid var(--line); border-radius: var(--radius-sm); padding: 0.55em 0.7em; }
  .stat-num { font-size: 1.08em; font-weight: 700; margin-top: 0.15em; }
  .timeline-btn { display: flex; align-items: center; gap: 0.45em; width: 100%; padding: 0.4em 0.6em; }
  .rec-full { white-space: pre-wrap; word-break: break-word; line-height: 1.55; }
  .legend-grid { display: grid; grid-template-columns: 1fr 1fr; gap: 0.45em; }
</style>
