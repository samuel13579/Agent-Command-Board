<script lang="ts">
  import type { AgentView, SessionInfo } from "../lib/api";
  import { limitTone, shortModel, type ParsedUsage } from "../lib/usage";
  import { botColor } from "../lib/util";

  let {
    agent,
    session,
    usage,
    modelName,
    taskLine,
    oninspect,
    onterminal,
    onmarkout,
  }: {
    agent: AgentView;
    session: SessionInfo | undefined;
    usage: ParsedUsage | null;
    modelName: string | null;
    taskLine: { kind: string; text: string };
    oninspect: () => void;
    onterminal: (id: number) => void;
    onmarkout: (name: string) => void;
  } = $props();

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

  const STATE_LABELS: Record<string, string> = {
    here: "active",
    listening: "waiting",
    done: "done",
    quiet: "quiet",
    out: "out",
    left: "left",
    away: "away",
    absent: "absent",
  };

  const stateColor = $derived(STATE_COLORS[agent.state] ?? "var(--muted)");
  const stateLabel = $derived(STATE_LABELS[agent.state] ?? agent.state);
  const limitTone5h = $derived(limitTone(usage?.limitLeft ?? null));
  const limitToneWeek = $derived(limitTone(usage?.weekLeft ?? null));
  const isLow = $derived(agent.low || !!usage?.low);
  const canMarkOut = $derived(!["out", "absent", "left", "done"].includes(agent.state));

  function meterTitle(label: string, left: number | null, extra?: string | null): string {
    if (left == null) return `${label}: not reported`;
    const used = 100 - left;
    return `${label}: ${left}% left (${used}% used)${extra ? ` · task used ${extra}` : ""}`;
  }
</script>

<article
  class="agent-card"
  class:need={!!session?.attention}
  class:low={isLow}
  style:--state-color={stateColor}
  title={agent.detail}
>
  <div
    class="card-main"
    role="button"
    tabindex="0"
    onclick={oninspect}
    onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); oninspect(); } }}
  >
    <div class="head-row">
      <div class="row minw0 grow">
        <span class="dot" style:background={stateColor}></span>
        <b class="ellipsis" style:color={botColor(agent.code)}>{agent.name}</b>
        <span class="state-pill">{stateLabel}</span>
      </div>
      {#if modelName}
        <span class="model-pill mono ellipsis" title={modelName}>{shortModel(modelName)}</span>
      {/if}
    </div>

    <div class="limits-grid">
      <div class="meter-box" title={meterTitle("5-hour limit", usage?.limitLeft ?? null, usage?.limitUsed)}>
        <div class="meter-head">
          <span class="meter-label">{usage?.stale ? "5h (last)" : "5h limit"}</span>
          <span class="meter-val tnum {limitTone5h}">{usage?.limitLeft != null ? `${usage.limitLeft}% left` : "—"}</span>
        </div>
        <div class="meter-track">
          <span class="meter-mark" title="15% low threshold"></span>
          {#if usage?.limitLeft != null}
            <div class="meter-fill {limitTone5h}" style:width="{usage.limitLeft}%"></div>
          {/if}
        </div>
      </div>

      <div class="meter-box" title={meterTitle("Weekly limit", usage?.weekLeft ?? null)}>
        <div class="meter-head">
          <span class="meter-label">Weekly</span>
          <span class="meter-val tnum {limitToneWeek}">{usage?.weekLeft != null ? `${usage.weekLeft}% left` : "—"}</span>
        </div>
        <div class="meter-track">
          <span class="meter-mark" title="15% low threshold"></span>
          {#if usage?.weekLeft != null}
            <div class="meter-fill {limitToneWeek}" style:width="{usage.weekLeft}%"></div>
          {/if}
        </div>
      </div>
    </div>

    {#if !usage}
      <div class="tiny muted no-usage">No usage reported yet</div>
    {/if}

    <div class="task-row" title="{taskLine.kind}: {taskLine.text}">
      <span class="task-kind">{taskLine.kind}</span>
      <span class="task-text ellipsis">{taskLine.text}</span>
    </div>

    {#if usage && (usage.tokens || usage.fresh || usage.ctxLeft != null || usage.codeAdd != null)}
      <div class="token-row">
        {#if usage.tokens}<span class="stat-chip tnum" title="Total tokens">{usage.tokens} tok</span>{/if}
        {#if usage.fresh}<span class="stat-chip tnum" title="Fresh (non-cached) tokens">{usage.fresh} fresh</span>{/if}
        {#if usage.ctxLeft != null}<span class="stat-chip tnum" title="Context window remaining">ctx {usage.ctxLeft}%</span>{/if}
        {#if usage.codeAdd != null && usage.codeDel != null}
          <span class="stat-chip tnum" title="Lines changed">
            <span class="add">+{usage.codeAdd}</span>/<span class="del">-{usage.codeDel}</span>
          </span>
        {/if}
      </div>
    {/if}
  </div>

  {#if session?.attention}
    <button class="needbtn small" onclick={() => onterminal(session.id)}>
      ⚠ Needs approval — Open terminal
    </button>
  {/if}

  <div class="foot-row">
    <div class="row">
      {#if session}
        <button class="outline small" title="Show terminal tab" onclick={() => onterminal(session.id)}>Terminal</button>
      {/if}
      {#if canMarkOut}
        <button class="outline small" title="Mark agent out of tokens" onclick={() => onmarkout(agent.name)}>Mark out</button>
      {/if}
    </div>
    <button class="outline small right" onclick={oninspect}>Details ›</button>
  </div>
</article>

<style>
  .agent-card {
    container-type: inline-size;
    background: var(--panel);
    border: 1px solid var(--line);
    border-left: 3px solid var(--state-color);
    border-radius: var(--radius);
    padding: 0.65em 0.78em;
    display: flex;
    flex-direction: column;
    gap: 0.45em;
    min-width: 0;
    box-shadow: var(--shadow-sm);
    transition: border-color 140ms ease, box-shadow 140ms ease, transform 140ms ease;
  }
  .agent-card:hover {
    border-color: var(--accent);
    border-left-color: var(--state-color);
  }
  .agent-card.need {
    border-color: color-mix(in srgb, var(--c-yellow) 70%, var(--line));
    background: color-mix(in srgb, var(--attn-bg) 35%, var(--panel));
  }
  .agent-card.low:not(.need) {
    border-color: color-mix(in srgb, var(--c-red) 55%, var(--line));
  }
  .card-main {
    display: flex;
    flex-direction: column;
    gap: 0.48em;
    cursor: pointer;
    border-radius: 6px;
  }
  .card-main:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .minw0 { min-width: 0; }
  .head-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.4em;
  }
  .state-pill {
    font-size: 0.75em;
    font-weight: 600;
    padding: 0.04em 0.48em;
    border-radius: 999px;
    border: 1px solid var(--line);
    background: var(--panel2);
    color: var(--muted);
    white-space: nowrap;
  }
  .model-pill {
    max-width: 48%;
    min-width: 0;
    font-size: 0.76em;
    padding: 0.08em 0.5em;
    border-radius: 999px;
    border: 1px solid var(--line-strong);
    background: var(--bg2);
    color: var(--text);
    flex: 0 1 auto;
  }
  .limits-grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.55em;
    padding: 0.42em 0.52em;
    background: var(--bg2);
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
  }
  .meter-box {
    display: flex;
    flex-direction: column;
    gap: 0.25em;
    min-width: 0;
  }
  .meter-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.3em;
    font-size: 0.78em;
  }
  .meter-label {
    color: var(--muted);
    font-weight: 500;
  }
  .meter-val {
    font-weight: 700;
    white-space: nowrap;
  }
  .meter-val.ok { color: var(--c-green); }
  .meter-val.warn { color: var(--c-yellow); }
  .meter-val.bad { color: var(--c-red); }
  .meter-val.unknown { color: var(--faint); }
  .meter-track {
    position: relative;
    height: 7px;
    border-radius: 999px;
    background: var(--panel3);
    overflow: hidden;
  }
  .meter-mark {
    position: absolute;
    left: 15%;
    top: 0;
    bottom: 0;
    width: 1px;
    background: color-mix(in srgb, var(--text) 28%, transparent);
    z-index: 2;
  }
  .meter-fill {
    height: 100%;
    border-radius: 999px;
    transition: width 240ms var(--ease);
  }
  .meter-fill.ok { background: var(--c-green-fill); }
  .meter-fill.warn { background: var(--c-yellow-fill); }
  .meter-fill.bad { background: var(--c-red-fill); }
  .no-usage {
    margin-top: -0.25em;
  }
  .task-row {
    display: flex;
    align-items: center;
    gap: 0.4em;
    font-size: 0.84em;
    min-width: 0;
  }
  .task-kind {
    font-size: 0.86em;
    font-weight: 600;
    color: var(--muted);
    background: var(--panel2);
    border: 1px solid var(--line);
    border-radius: 5px;
    padding: 0.02em 0.42em;
    flex: none;
  }
  .task-text {
    color: var(--text);
    min-width: 0;
  }
  .token-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.3em;
  }
  .stat-chip {
    font-size: 0.76em;
    padding: 0.05em 0.45em;
    border-radius: 5px;
    border: 1px solid var(--line);
    background: var(--panel2);
    color: var(--muted);
  }
  .add { color: var(--c-green); font-weight: 600; }
  .del { color: var(--c-red); font-weight: 600; }
  .needbtn {
    width: 100%;
    background: var(--attn-bg);
    border-color: color-mix(in srgb, var(--c-yellow) 70%, var(--line));
    color: var(--text);
    font-weight: 600;
    text-align: left;
  }
  .needbtn:hover {
    border-color: var(--c-yellow);
  }
  .foot-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 0.35em;
    padding-top: 0.25em;
    border-top: 1px solid color-mix(in srgb, var(--line) 65%, transparent);
  }
  @container (max-width: 235px) {
    .limits-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
