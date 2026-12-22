<script lang="ts">
  import { onMount, tick } from "svelte";
  import { api, errText, type PlanReply } from "../lib/api";
  import { app, ask, fail, toast } from "../lib/state.svelte";
  import { markdown } from "../lib/util";

  // Plan a task: talk a large task through with an agent (it asks questions first), then have it write one big
  // prompt for the team, see what it costs in tokens, save it as a note, and send it to the Dispatch box.

  interface Turn { role: "user" | "assistant"; text: string; seconds?: number; tin?: number; tout?: number; build?: boolean }
  interface Session { agent: string; board: string; turns: Turn[]; prompt: string; agents: number; title: string }

  const KEY = "acb.plan.session";
  const BUILD = "BUILD THE PROMPT now from everything above. Reply with only the prompt, using the headings you were given.";

  function blank(): Session {
    return { agent: app.settings?.last_head || "claude-code", board: app.board, turns: [], prompt: "", agents: Math.max(1, app.settings?.last_picks?.length || 2), title: "" };
  }
  function load(): Session {
    try { const s = JSON.parse(localStorage.getItem(KEY) || ""); if (s && Array.isArray(s.turns)) return { ...blank(), ...s }; } catch {}
    return blank();
  }

  let s: Session = $state(load());
  let input = $state("");
  let busy = $state(false);
  let started = $state(0);
  let now = $state(Date.now());
  let tpl = $state("");
  let msgsEl: HTMLDivElement | undefined = $state();
  let tab: "edit" | "view" = $state("view");

  $effect(() => { localStorage.setItem(KEY, JSON.stringify(s)); });

  const found = (id: string) => app.found.find((f) => f.id === id);
  const agents = $derived(app.adapters.filter((a) => a.kind === "cli" && a.launch.headless.length && found(a.id)?.state !== "missing" && !!found(a.id)));
  const board = $derived(app.boards.find((b) => b.name === s.board));
  const team = $derived(app.settings?.agents.filter((x) => x.enabled).map((x) => x.adapter).join(", ") || "the agents");

  $effect(() => { if (agents.length && !agents.some((a) => a.id === s.agent)) s.agent = agents[0].id; });

  onMount(() => {
    api.getTemplate("plan").then((t) => (tpl = t.text)).catch(() => {});
    const h = setInterval(() => (now = Date.now()), 500);
    return () => clearInterval(h);
  });

  const est = (t: string) => Math.ceil(t.length / 4);
  const fmt = (n: number) => (n >= 10000 ? `${(n / 1000).toFixed(0)}k` : n >= 1000 ? `${(n / 1000).toFixed(1)}k` : `${n}`);
  const totals = $derived({
    turns: s.turns.filter((t) => t.role === "assistant").length,
    tin: s.turns.reduce((a, t) => a + (t.tin ?? 0), 0),
    tout: s.turns.reduce((a, t) => a + (t.tout ?? 0), 0),
    secs: s.turns.reduce((a, t) => a + (t.seconds ?? 0), 0),
  });
  const promptTokens = $derived(est(s.prompt));
  const sections = $derived((s.prompt.match(/^#{1,3} /gm) ?? []).length);
  const checklist = $derived([
    { ok: /^##\s*goal/im.test(s.prompt), label: "Goal" },
    { ok: /^##\s*context/im.test(s.prompt), label: "Context" },
    { ok: /^##\s*requirements/im.test(s.prompt), label: "Requirements" },
    { ok: /^##\s*(parts|.*parallel)/im.test(s.prompt), label: "Parts" },
    { ok: /^##\s*done when/im.test(s.prompt), label: "Done when" },
  ]);

  async function system(): Promise<string> {
    const vars: Record<string, string> = { user: app.settings?.user_name || "the user", team, project: board?.project || board?.dir || "" };
    try { return (await api.renderTemplate(tpl, vars))[0]; } catch { return tpl; }
  }

  async function transcript(): Promise<string> {
    const conv = s.turns.map((t) => `${t.role === "user" ? "USER" : "ASSISTANT"}:\n${t.text}`).join("\n\n");
    return `<instructions>\n${await system()}\n</instructions>\n\n<conversation>\n${conv}\n</conversation>\n\nWrite the next ASSISTANT reply only.`;
  }

  async function scroll() { await tick(); msgsEl?.scrollTo({ top: msgsEl.scrollHeight, behavior: "smooth" }); }

  async function run(confirmPaid = false): Promise<PlanReply | null> {
    busy = true; started = Date.now();
    try {
      return await api.planAsk({ agent: s.agent, text: await transcript(), cwd: board?.project || "", confirm_paid: confirmPaid });
    } catch (e) {
      const m = errText(e);
      if (m.startsWith("PAID:") && (await ask(`${m.slice(5)}. Ask it anyway?`, { yes: "Ask (may cost money)", no: "Cancel", danger: true }))) { busy = false; return run(true); }
      fail(m);
      return null;
    } finally { busy = false; }
  }

  async function send(text: string, build = false) {
    if (busy || !text.trim()) return;
    if (!s.agent) return fail("No agent with a one-shot mode found. Models > Detect.");
    if (!s.turns.length) s.title = text.trim().split("\n")[0].slice(0, 70);
    s.turns.push({ role: "user", text: text.trim(), build });
    input = "";
    await scroll();
    const r = await run();
    if (!r) { s.turns.pop(); input = text; return; }
    s.turns.push({ role: "assistant", text: r.text, seconds: r.seconds, tin: r.tokens_in, tout: r.tokens_out, build });
    if (build) { s.prompt = r.text; tab = "view"; }
    await scroll();
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); send(input); }
  }

  async function restart() {
    if (s.turns.length && !(await ask("Start a new plan? This conversation and its prompt are cleared (save the prompt as a note first if you want it).", { yes: "Start over", no: "Keep it" }))) return;
    s = blank();
  }

  function toDispatch() {
    if (!s.prompt.trim()) return;
    if (s.board) app.board = s.board;
    app.prefillTask = s.prompt;
    app.view = "board";
    toast("Prompt is in the Dispatch box: pick the agents and press Dispatch.", "ok");
  }

  async function saveNote() {
    const name = (s.title || "plan").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 40) || "plan";
    const d = new Date();
    const stamp = `${String(d.getMonth() + 1).padStart(2, "0")}${String(d.getDate()).padStart(2, "0")}`;
    const meta = `<!-- plan: ${totals.turns} AI turns, ~${fmt(totals.tin + totals.tout)} tokens to plan, prompt ~${fmt(promptTokens)} tokens -->\n`;
    try { const p = await api.saveNote(`${stamp}-${name}-prompt`, meta + s.prompt); toast(`Saved note: ${p}. Attach it to any dispatch under Notes.`, "ok", undefined, 8000); } catch (e) { fail(e); }
  }

  async function copy() {
    try { await navigator.clipboard.writeText(s.prompt); toast("Prompt copied.", "ok"); } catch (e) { fail(e); }
  }
</script>

<div class="plan">
  <div class="convo">
    <div class="top row wrap">
      <h1 class="grow">Plan a task</h1>
      <label class="row small">Ask
        <select bind:value={s.agent} disabled={busy}>
          {#each agents as a}<option value={a.id}>{a.name}</option>{/each}
          {#if !agents.length}<option value="">no agent found</option>{/if}
        </select></label>
      <label class="row small">about board
        <select bind:value={s.board} disabled={busy}><option value="">(none)</option>{#each app.boards as b}<option value={b.name}>{b.name}</option>{/each}</select></label>
      <button class="outline small" onclick={restart} disabled={busy}>New plan</button>
    </div>

    <div class="msgs" bind:this={msgsEl}>
      {#if !s.turns.length}
        <div class="intro">
          <p><b>Think a big task through before the agents start.</b> Describe what you want in your own words. The AI reads {board?.project ? "the board's project folder" : "what you write"}, restates the goal and asks a few questions (with suggested defaults). Answer, or say “defaults are fine”.</p>
          <p>When it is clear, press <b>Build the prompt</b>: you get one complete prompt (goal, context, requirements, parts that can run in parallel, done-when checks) to edit, save as a note, or send straight to Dispatch.</p>
          <p class="muted small">Runs {agents.find((a) => a.id === s.agent)?.name ?? "the agent"} one-shot on your subscription; each turn re-sends the conversation, so tokens are shown per turn. Change how it plans in Prompts &gt; “plan”.</p>
        </div>
      {/if}
      {#each s.turns as t, i (i)}
        <div class="msg {t.role}" class:build={t.build}>
          <div class="who tiny muted">{t.role === "user" ? (t.build ? "You: build the prompt" : "You") : agents.find((a) => a.id === s.agent)?.name ?? "AI"}
            {#if t.role === "assistant"}<span class="faint"> · {t.seconds?.toFixed(0)}s · in ~{fmt(t.tin ?? 0)} · out ~{fmt(t.tout ?? 0)} tokens</span>{/if}</div>
          {#if t.role === "assistant"}<div class="md">{@html markdown(t.text)}</div>{:else if !t.build}<div class="pre">{t.text}</div>{/if}
        </div>
      {/each}
      {#if busy}<div class="msg assistant thinking tiny muted">Thinking… {Math.round((now - started) / 1000)}s</div>{/if}
    </div>

    <div class="composer">
      <textarea rows="3" bind:value={input} onkeydown={onkey} disabled={busy}
        placeholder={s.turns.length ? "Answer the questions (or “defaults are fine”)…  Ctrl+Enter to send" : "What do you want to get done? e.g. “Add user accounts with login to the web app, and keep the old data.”  Ctrl+Enter"}></textarea>
      <div class="row">
        <button class="primary" disabled={busy || !input.trim()} onclick={() => send(input)}>{s.turns.length ? "Answer" : "Start planning"}</button>
        <span class="grow"></span>
        <button disabled={busy || !s.turns.length} onclick={() => send(input.trim() ? `${input.trim()}\n\n${BUILD}` : BUILD, true)} title="Have the AI write the full prompt for the agents from this conversation">Build the prompt →</button>
      </div>
    </div>
  </div>

  <aside class="result">
    <div class="section-title row">The prompt
      <span class="right row">
        <button class="ghost tiny" class:on={tab === "view"} onclick={() => (tab = "view")}>View</button>
        <button class="ghost tiny" class:on={tab === "edit"} onclick={() => (tab = "edit")}>Edit</button>
      </span>
    </div>
    {#if !s.prompt}
      <div class="empty-prompt muted small">Nothing yet. Plan on the left, then press <b>Build the prompt</b>. You can also paste or type one under Edit.</div>
    {/if}
    {#if tab === "edit" || !s.prompt}
      <textarea class="mono prompt" bind:value={s.prompt} spellcheck="false" placeholder="# Task title&#10;## Goal&#10;…"></textarea>
    {:else}
      <div class="md prompt view">{@html markdown(s.prompt)}</div>
    {/if}

    <div class="metrics">
      <div class="stat"><b>~{fmt(promptTokens)}</b><span>prompt tokens</span></div>
      <div class="stat" title="Every agent receives the prompt (plus the template and skills), so it is paid once per agent">
        <b>~{fmt(promptTokens * s.agents)}</b><span>for <input type="number" min="1" max="9" bind:value={s.agents} /> agents</span></div>
      <div class="stat"><b>~{fmt(totals.tin + totals.tout)}</b><span>spent planning ({totals.turns} turn{totals.turns === 1 ? "" : "s"}, {Math.round(totals.secs)}s)</span></div>
      <div class="stat"><b>{s.prompt.split(/\s+/).filter(Boolean).length}</b><span>words · {sections} headings</span></div>
    </div>
    {#if s.prompt}
      <div class="check row wrap tiny">
        {#each checklist as c}<span class="chip tiny" class:ok={c.ok} class:warn={!c.ok} title={c.ok ? "Has this section" : "Missing: agents do better work with it"}>{c.ok ? "✓" : "–"} {c.label}</span>{/each}
        {#if promptTokens > 6000}<span class="chip warn tiny" title="Long prompts are paid by every agent; move background to a note">long: move background to a note?</span>{/if}
      </div>
    {/if}

    <div class="actions row wrap">
      <button class="primary grow" disabled={!s.prompt.trim()} onclick={toDispatch} title="Put this prompt in the board's Dispatch box">Send to Dispatch</button>
      <button disabled={!s.prompt.trim()} onclick={saveNote} title="Save in the library notes, so you can attach it to dispatches">Save as note</button>
      <button disabled={!s.prompt.trim()} onclick={copy}>Copy</button>
    </div>
  </aside>
</div>

<style>
  .plan { display: grid; grid-template-columns: minmax(380px, 1fr) minmax(340px, 0.9fr); height: 100%; min-height: 0; }
  .convo { display: flex; flex-direction: column; min-height: 0; border-right: 1px solid var(--line); }
  .top { padding: 0.8em 1.2em 0.5em; gap: 0.7em; }
  .top h1 { margin: 0; }
  .msgs { flex: 1; overflow: auto; padding: 0.4em 1.2em 1em; display: flex; flex-direction: column; gap: 0.7em; }
  .intro { background: var(--bg2); border: 1px solid var(--line); border-radius: 8px; padding: 0.4em 1em; max-width: 52em; }
  .msg { border-radius: 8px; padding: 0.55em 0.85em; max-width: 92%; }
  .msg.user { align-self: flex-end; background: var(--accent-soft); border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent); }
  .msg.user.build { padding: 0.3em 0.7em; }
  .msg.assistant { align-self: flex-start; background: var(--panel); border: 1px solid var(--line); }
  .msg.assistant.build { border-color: var(--accent); }
  .who { margin-bottom: 0.25em; }
  .pre { white-space: pre-wrap; }
  .md :global(p:first-child) { margin-top: 0; }
  .md :global(p:last-child) { margin-bottom: 0; }
  .composer { border-top: 1px solid var(--line); padding: 0.6em 1.2em 0.8em; display: flex; flex-direction: column; gap: 0.45em; background: var(--bg2); }
  .composer textarea { resize: vertical; min-height: 3.5em; }
  .result { display: flex; flex-direction: column; min-height: 0; padding: 0.8em 1.2em; gap: 0.6em; overflow: auto; }
  .result .section-title .right { margin-left: auto; gap: 0.2em; }
  .ghost.on { color: var(--accent); border-color: var(--accent); }
  .prompt { flex: 1; min-height: 240px; }
  textarea.prompt { resize: vertical; }
  .prompt.view { overflow: auto; background: var(--panel); border: 1px solid var(--line); border-radius: 6px; padding: 0.4em 1em; }
  .empty-prompt { padding: 0.3em 0; }
  .metrics { display: grid; grid-template-columns: repeat(4, 1fr); gap: 0.45em; }
  .stat { background: var(--panel); border: 1px solid var(--line); border-radius: 6px; padding: 0.4em 0.6em; display: flex; flex-direction: column; }
  .stat b { font-size: 1.15em; }
  .stat span { font-size: 0.78em; color: var(--muted); }
  .stat input { width: 3em; padding: 0 0.2em; font-size: 1em; }
  .check { gap: 0.3em; }
  @media (max-width: 1100px) { .metrics { grid-template-columns: 1fr 1fr; } }
</style>
