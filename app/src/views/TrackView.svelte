<script lang="ts">
  import { onMount } from "svelte";
  import { api, type AgentStat, type TrackEntry } from "../lib/api";
  import { app, fail, toast } from "../lib/state.svelte";
  import { botColor } from "../lib/util";

  let entries: TrackEntry[] = $state([]);
  let agents: AgentStat[] = $state([]);
  let filter = $state("");
  let open: TrackEntry | null = $state(null);
  let score = $state(0);
  let comment = $state("");

  async function load() {
    try { const r = await api.trackRecord(); entries = r.entries.reverse(); agents = r.agents; } catch (e) { fail(e); }
  }
  onMount(load);

  const shown = $derived(entries.filter((e) => !filter || [e.agent, e.board, e.category, e.task_text, e.text, e.status].some((x) => x?.toLowerCase().includes(filter.toLowerCase()))));

  async function rate() {
    if (!open || !score) return;
    try { await api.rate(open.board, open.id, score, comment); toast("Rated.", "ok"); open = null; score = 0; comment = ""; await load(); } catch (e) { fail(e); }
  }
  const f1 = (n: number | null) => (n == null ? "—" : n.toFixed(1));
  const kt = (n: number | null | undefined) => (n == null ? "" : n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1000 ? `${Math.round(n / 1000)}k` : `${n}`);
  const avgOf = (xs: number[]) => (xs.length ? xs.reduce((a, b) => a + b, 0) / xs.length : null);

  // Metrics over what the filter shows (a board, an agent, a category...): what work costs in time and tokens.
  const work = $derived(shown.filter((e) => e.role !== "lead" || e.tokens != null));
  const totals = $derived({
    tasks: work.length,
    tokens: work.reduce((a, e) => a + (e.tokens ?? 0), 0),
    fresh: work.reduce((a, e) => a + (e.fresh ?? 0), 0),
    minutes: work.reduce((a, e) => a + (e.minutes ?? 0), 0),
    withTokens: work.filter((e) => e.tokens != null).length,
    rated: work.filter((e) => e.rating != null).length,
  });
  const byCat = $derived.by(() => {
    const m = new Map<string, TrackEntry[]>();
    for (const e of work) { const k = e.category || e.role || "other"; m.set(k, [...(m.get(k) ?? []), e]); }
    return [...m.entries()].map(([cat, es]) => ({
      cat, n: es.length,
      min: avgOf(es.flatMap((e) => (e.minutes != null ? [e.minutes] : []))),
      tok: avgOf(es.flatMap((e) => (e.tokens != null ? [e.tokens] : []))),
      rating: avgOf(es.flatMap((e) => (e.rating != null ? [e.rating] : []))),
    })).sort((a, b) => b.n - a.n);
  });
  const maxTok = $derived(Math.max(1, ...byCat.map((c) => c.tok ?? 0)));
  const daily = $derived.by(() => {
    const m = new Map<string, number>();
    for (const e of work) if (e.tokens != null) { const d = e.start.slice(0, 10); m.set(d, (m.get(d) ?? 0) + e.tokens); }
    return [...m.entries()].sort((a, b) => a[0].localeCompare(b[0])).slice(-14);
  });
  const maxDay = $derived(Math.max(1, ...daily.map((d) => d[1])));
</script>

<div class="page">
  <div class="row"><h1 class="grow">Track record</h1><input bind:value={filter} placeholder="Filter by agent, board, category…" /><button onclick={load}>Refresh</button></div>
  <p class="lead">Every finished piece of work across your boards, with your 1-10 ratings. A head reads this before it splits a task, to give each agent what it does best.</p>

  <div class="tiles">
    <div class="tile"><b>{totals.tasks}</b><span>pieces of work{filter ? " (filtered)" : ""}</span></div>
    <div class="tile"><b>{kt(totals.tokens) || "0"}</b><span>tokens ({totals.withTokens} measured)</span></div>
    <div class="tile"><b>{kt(totals.withTokens ? Math.round(totals.tokens / totals.withTokens) : null) || "—"}</b><span>tokens per piece</span></div>
    <div class="tile"><b>{Math.round(totals.minutes)}</b><span>minutes of agent work</span></div>
    <div class="tile"><b>{totals.tasks ? Math.round((100 * totals.rated) / totals.tasks) : 0}%</b><span>rated by you</span></div>
  </div>

  <div class="metrics2">
    <div class="card">
      <div class="section-title">By kind of work <span class="faint tiny">avg per piece</span></div>
      <table class="small cat">
        <thead><tr><th>Kind</th><th>Done</th><th>Min</th><th>Tokens</th><th></th><th>Rating</th></tr></thead>
        <tbody>
          {#each byCat as c (c.cat)}
            <tr class="norow"><td>{c.cat}</td><td>{c.n}</td><td>{c.min != null ? Math.round(c.min) : "—"}</td><td>{kt(c.tok != null ? Math.round(c.tok) : null) || "—"}</td>
              <td class="barcell"><div class="bar" style:width={`${(100 * (c.tok ?? 0)) / maxTok}%`}></div></td><td>{f1(c.rating)}</td></tr>
          {:else}<tr class="norow"><td colspan="6" class="muted">Nothing yet.</td></tr>{/each}
        </tbody>
      </table>
    </div>
    <div class="card">
      <div class="section-title">Tokens per day <span class="faint tiny">last 14 days with work</span></div>
      {#if daily.length}
        <div class="days">
          {#each daily as [d, n] (d)}<div class="day" title={`${d}: ${kt(n)} tokens`}><div class="col" style:height={`${Math.max(3, (100 * n) / maxDay)}%`}></div><span class="tiny faint">{d.slice(8)}</span></div>{/each}
        </div>
      {:else}<div class="muted small">No token counts yet: agents post them with the token-usage skill when they finish.</div>{/if}
    </div>
  </div>

  <div class="grid2">
    {#each agents as a}
      <div class="card">
        <div class="row"><b style:color={botColor(a.agent.slice(0, 2))}>{a.agent}</b><span class="muted small grow">{a.count} done · {a.rated} rated</span><span class="big">{f1(a.avg_rating)}</span><span class="muted small">/10</span></div>
        <div class="small muted">~{f1(a.avg_minutes)} min per task{a.avg_fresh ? ` · ~${Math.round(a.avg_fresh / 1000)}k fresh tokens` : ""}</div>
        <div class="cats">{#each a.by_category as c}<span class="chip small">{c.category} {c.count}{c.avg_rating != null ? ` · ${c.avg_rating.toFixed(1)}` : ""}</span>{/each}</div>
      </div>
    {:else}<div class="muted">Nothing finished yet.</div>{/each}
  </div>

  <div class="section-title">Work</div>
  <table class="small">
    <thead><tr><th>When</th><th>Board</th><th>Agent</th><th>Kind</th><th>What</th><th>Status</th><th>Min</th><th>Tokens</th><th>Code</th><th>Rating</th></tr></thead>
    <tbody>
      {#each shown.slice(0, 300) as e (e.board + e.id + e.agent)}
        <tr onclick={() => { open = e; score = e.rating ?? 0; comment = e.comment ?? ""; }}>
          <td class="mono faint">{e.start.slice(5, 16)}</td><td>{e.board}</td><td>{e.agent}</td><td>{e.role}{e.category ? ` · ${e.category}` : ""}</td>
          <td class="what">{e.summary || e.text}</td><td>{e.status}</td><td>{e.minutes != null ? Math.round(e.minutes) : ""}</td><td class="mono" title={e.fresh != null ? `${kt(e.fresh)} fresh (not cached)` : ""}>{kt(e.tokens)}</td><td class="mono faint">{e.code ?? ""}</td><td>{e.rating ?? ""}</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

{#if open}
  <div class="modal-back" role="presentation" onclick={() => (open = null)}>
    <div class="modal" style="width: 720px" role="dialog" aria-label="Work" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (open = null)}>
      <header><h2 class="grow">{open.agent} · {open.board} {open.id}</h2></header>
      <div class="body">
        <div class="section-title">Task</div><div>{open.task_text}</div>
        {#if open.done_text}<div class="section-title">What changed</div><div>{open.done_text}</div>{/if}
        <div class="row wrap small muted" style="margin-top: 0.6em">
          {#if open.minutes != null}<span class="chip">{Math.round(open.minutes)} min</span>{/if}
          {#if open.tokens != null}<span class="chip">{kt(open.tokens)} tokens</span>{/if}
          {#if open.fresh != null}<span class="chip">{kt(open.fresh)} fresh</span>{/if}
          {#if open.code}<span class="chip">code {open.code}</span>{/if}
          {#if open.category}<span class="chip">{open.category}</span>{/if}
        </div>
        {#if open.try}<div class="section-title">How to try it</div><div>{open.try}</div>{/if}
        <div class="section-title">Your rating</div>
        <div class="row wrap">{#each Array.from({ length: 10 }, (_, i) => i + 1) as n}<button class:primary={score === n} onclick={() => (score = n)}>{n}</button>{/each}</div>
        <input style="width: 100%; margin-top: 0.5em" bind:value={comment} placeholder="Comment (optional)" />
      </div>
      <footer><button onclick={() => { app.board = open!.board; app.view = "board"; open = null; }}>Open board</button><button onclick={() => (open = null)}>Close</button><button class="primary" disabled={!score} onclick={rate}>Save rating</button></footer>
    </div>
  </div>
{/if}

<style>
  .big { font-size: 1.5em; font-weight: 700; }
  .cats { display: flex; flex-wrap: wrap; gap: 0.3em; margin-top: 0.4em; }
  table { width: 100%; border-collapse: collapse; }
  th { text-align: left; color: var(--muted); font-weight: 500; border-bottom: 1px solid var(--line); padding: 0.3em 0.5em; }
  td { padding: 0.3em 0.5em; border-bottom: 1px solid color-mix(in srgb, var(--line) 50%, transparent); vertical-align: top; }
  tbody tr { cursor: pointer; }
  tbody tr:hover { background: var(--panel); }
  .what { max-width: 520px; }
  .tiles { display: grid; grid-template-columns: repeat(5, 1fr); gap: 0.6em; margin-bottom: 0.9em; }
  .tile { background: var(--panel); border: 1px solid var(--line); border-radius: 8px; padding: 0.55em 0.8em; display: flex; flex-direction: column; }
  .tile b { font-size: 1.45em; }
  .tile span { color: var(--muted); font-size: 0.82em; }
  .metrics2 { display: grid; grid-template-columns: 1.3fr 1fr; gap: 0.8em; margin-bottom: 1em; }
  .metrics2 .section-title { margin-top: 0; }
  .cat .barcell { width: 30%; }
  .bar { height: 0.55em; border-radius: 3px; background: var(--accent); opacity: 0.75; }
  tr.norow { cursor: default; }
  tr.norow:hover { background: none; }
  .days { display: flex; align-items: flex-end; gap: 4px; height: 120px; }
  .day { flex: 1; display: flex; flex-direction: column; align-items: center; height: 100%; justify-content: flex-end; gap: 2px; }
  .day .col { width: 100%; max-width: 26px; background: var(--accent); border-radius: 3px 3px 0 0; opacity: 0.8; }
  @media (max-width: 1100px) { .tiles { grid-template-columns: repeat(3, 1fr); } .metrics2 { grid-template-columns: 1fr; } }
</style>
