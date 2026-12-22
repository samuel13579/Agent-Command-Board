<script lang="ts">
  import { onMount, tick } from "svelte";
  import { dropFiles, pasteImages, thumbOf, addPaths, isImage, baseName } from "../lib/drop";
  import { api, errText, on, type ModelInfo, type SavedChat } from "../lib/api";
  import { ask, app, detect, fail } from "../lib/state.svelte";
  import { markdown, uid } from "../lib/util";

  let list: { id: string; title: string; model: string; server: string; modified: number }[] = $state([]);
  let chat: SavedChat = $state(blank());
  let input = $state("");
  let busy = $state(false);
  let showSystem = $state(false);
  let models: ModelInfo[] = $state([]);
  let msgsEl: HTMLDivElement | undefined = $state();

  function blank(): SavedChat {
    return { id: uid(), title: "New chat", server: "", provider: "", model: "", effort: "", system: "", messages: [] };
  }

  const servers = $derived(app.found.filter((f) => (f.kind === "server" && f.state === "ready") || (f.kind === "api" && f.providers.length)));
  const server = $derived(app.found.find((f) => f.id === chat.server));
  const apiAdapter = $derived(app.adapters.find((a) => a.id === chat.server && a.kind === "api"));
  const efforts = $derived(models.find((m) => m.id === chat.model)?.efforts ?? []);

  $effect(() => {
    // Pick a server and model when none is set.
    if (!chat.server && servers.length) chat.server = servers[0].id;
  });

  $effect(() => {
    const s = chat.server;
    models = [];
    if (!s) return;
    const f = app.found.find((x) => x.id === s);
    if (f?.kind === "server") {
      models = f.models;
      if (!models.length) api.listModels(s, false).then((m) => { if (chat.server === s) models = m; }).catch(() => {});
    }
  });

  $effect(() => {
    if (models.length && !models.some((m) => m.id === chat.model) && server?.kind === "server") chat.model = models.find((m) => !m.capabilities.includes("embedding"))?.id ?? models[0].id;
  });

  $effect(() => {
    if (app.chatTarget) {
      const t = app.chatTarget;
      app.chatTarget = null;
      chat = { ...blank(), server: t.server, model: t.model };
    }
  });

  async function refreshList() { list = await api.chatList(); }

  async function open(id: string) {
    try { chat = await api.chatLoad(id); await scroll(); } catch (e) { fail(e); }
  }

  async function scroll() { await tick(); msgsEl?.scrollTo({ top: msgsEl.scrollHeight }); }

  // Files dropped on (or pictures pasted into) the message box, sent with the next message (images as pictures, text files inline).
  let files: string[] = $state([]);

  async function send() {
    const text = input.trim() || (files.length ? "See the attached files." : "");
    if (!text || busy) return;
    if (!chat.model) return fail("Pick a model first.");
    chat.messages.push(files.length ? { role: "user", content: text, files: [...files] } : { role: "user", content: text });
    files = [];
    if (chat.title === "New chat") chat.title = text.slice(0, 60);
    input = "";
    await stream(false);
  }

  async function stream(confirmPaid: boolean) {
    const history = chat.messages.map((m) => ({ role: m.role, content: m.content, files: m.files ?? [] }));
    chat.messages.push({ role: "assistant", content: "", thinking: "" });
    busy = true;
    await scroll();
    try {
      await api.chatSend({ id: chat.id, server: chat.server, provider: chat.provider, model: chat.model, effort: chat.effort, system: chat.system, confirm_paid: confirmPaid, messages: history });
    } catch (e) {
      chat.messages.pop();
      busy = false;
      const msg = errText(e);
      if (msg.startsWith("PAID:") && (await ask(`${msg.slice(5)}.\n\nThis may cost money per token. Send anyway?`, { yes: "Send and pay", no: "No, don't send", danger: true }))) return stream(true);
      fail(msg.replace(/^PAID:/, ""));
    }
  }

  onMount(() => {
    refreshList();
    const un = [
      on<{ id: string; content: string; thinking: string }>("chat-delta", (d) => {
        if (d.id !== chat.id) return;
        const m = chat.messages[chat.messages.length - 1];
        m.content += d.content;
        m.thinking = (m.thinking ?? "") + d.thinking;
        if (msgsEl && msgsEl.scrollHeight - msgsEl.scrollTop - msgsEl.clientHeight < 120) scroll();
      }),
      on<{ id: string; error: string | null; seconds: number; tokens: number | null }>("chat-done", async (d) => {
        if (d.id !== chat.id) return;
        busy = false;
        const m = chat.messages[chat.messages.length - 1];
        m.seconds = d.seconds;
        m.tokens = d.tokens;
        if (d.error) m.content += `\n\n**Error:** ${d.error}`;
        await api.chatSave(chat.id, $state.snapshot(chat)).catch(() => {});
        refreshList();
      }),
    ];
    return () => un.forEach((p) => p.then((f) => f()));
  });

  async function remove(id: string) {
    if (!(await ask("Delete this chat?", { yes: "Delete", no: "Keep", danger: true }))) return;
    await api.chatDelete(id).catch(fail);
    if (chat.id === id) chat = blank();
    refreshList();
  }
</script>

<div class="chat">
  <aside>
    <button class="primary" style="width: 100%" onclick={() => (chat = { ...blank(), server: chat.server, model: chat.model, effort: chat.effort })}>+ New chat</button>
    <div class="section-title">Saved</div>
    {#each list as c (c.id)}
      <div class="list-item row" class:active={c.id === chat.id} role="button" tabindex="0" onclick={() => open(c.id)} onkeydown={(e) => e.key === "Enter" && open(c.id)}>
        <div class="grow ellipsis"><div class="ellipsis">{c.title}</div><div class="tiny faint ellipsis">{c.model}</div></div>
        <button class="ghost small" aria-label="Delete" onclick={(e) => { e.stopPropagation(); remove(c.id); }}>✕</button>
      </div>
    {:else}<div class="muted small">No saved chats.</div>{/each}
  </aside>

  <section class="main">
    <div class="bar row wrap">
      <select bind:value={chat.server} title="Where the model runs">
        {#each servers as s}<option value={s.id}>{s.name}</option>{/each}
        {#if !servers.length}<option value="">no model server running</option>{/if}
      </select>
      {#if apiAdapter}
        <select bind:value={chat.provider}>{#each apiAdapter.providers.filter((p) => server?.providers.includes(p.id)) as p}<option value={p.id}>{p.name}</option>{/each}</select>
        <input bind:value={chat.model} placeholder="model id (e.g. gpt-4.1-mini)" />
        <span class="chip warn">pay per token</span>
      {:else if servers.length}
        <select bind:value={chat.model} title="Model">{#each models as m}<option value={m.id}>{m.label || m.id}{m.capabilities.includes("embedding") ? " (embedding only)" : ""}</option>{/each}</select>
      {/if}
      {#if efforts.length}
        <select bind:value={chat.effort} title="Thinking"><option value="">default thinking</option>{#each efforts as e}<option value={e}>thinking: {e}</option>{/each}</select>
      {/if}
      <button class="ghost small" onclick={() => (showSystem = !showSystem)}>{showSystem ? "▾" : "▸"} System prompt{chat.system ? " (set)" : ""}</button>
      <button class="ghost small right" onclick={() => detect(false)}>{app.detecting ? "…" : "↻ servers"}</button>
    </div>
    {#if showSystem}<div class="sys"><textarea rows="3" bind:value={chat.system} placeholder="Instructions for the model for this whole chat (optional)"></textarea></div>{/if}

    <div class="msgs" bind:this={msgsEl}>
      {#if !servers.length}
        <div class="empty">
          <p>No model server is running.</p>
          <p class="small">Install <b>Ollama</b> (ollama.com) or <b>LM Studio</b> (lmstudio.ai), start it, get a model (<code>ollama pull llama3.2</code>), then click ↻ servers.</p>
        </div>
      {:else if !chat.messages.length}
        <div class="empty">Ask {chat.model || "the model"} anything. Ctrl+Enter sends.</div>
      {/if}
      {#each chat.messages as m, i}
        <div class="msg {m.role}">
          {#if m.thinking}<details class="thinking" open={busy && i === chat.messages.length - 1 && !m.content}><summary class="small muted">Thinking</summary><div class="small muted pre">{m.thinking}</div></details>{/if}
          {#if m.role === "assistant"}
            <div class="md">{@html markdown(m.content || (busy && i === chat.messages.length - 1 ? "…" : ""))}</div>
            {#if m.seconds}<div class="tiny faint">{m.seconds.toFixed(1)} s{m.tokens ? ` · ${m.tokens} tokens · ${(m.tokens / m.seconds).toFixed(0)} tok/s` : ""}</div>{/if}
          {:else}<div class="pre">{m.content}</div>{#if m.files?.length}<div class="row wrap fchips">{#each m.files as f}<span class="chip tiny" title={f}>{isImage(f) ? "🖼" : "📄"} {baseName(f)}</span>{/each}</div>{/if}{/if}
        </div>
      {/each}
    </div>

    {#if files.length}
      <div class="row wrap fchips pending">
        {#each files as f (f)}<span class="chip small" title={f}>{#if thumbOf(f)}<img class="thumb" src={thumbOf(f)} alt="" />{:else}{isImage(f) ? "🖼" : "📄"}{/if} {baseName(f)}<button class="ghost tiny" aria-label="Remove {baseName(f)}" onclick={() => (files = files.filter((x) => x !== f))}>✕</button></span>{/each}
      </div>
    {/if}
    <div class="input row" use:dropFiles={(paths) => (files = addPaths(files, paths))} use:pasteImages={(paths) => (files = addPaths(files, paths))}>
      <textarea rows="3" bind:value={input} placeholder="Message… (paste an image or drop files here to attach them)" disabled={!servers.length}
        onkeydown={(e) => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); send(); } }}></textarea>
      {#if busy}<button onclick={() => api.chatStop(chat.id)}>Stop</button>{:else}<button class="primary" disabled={(!input.trim() && !files.length) || !chat.model} onclick={() => send()}>Send</button>{/if}
    </div>
  </section>
</div>

<style>
  .fchips { gap: 0.3em; flex-wrap: wrap; margin-top: 0.3em; }
  .thumb { height: 2.2em; max-width: 5em; object-fit: cover; border-radius: 3px; vertical-align: middle; }
  .fchips.pending { padding: 0.3em 1em 0; }
  .fchips button { padding: 0 0.2em; min-height: 0; }
  .input:global(.drop-over) { outline: 2px dashed var(--c-blue); outline-offset: -4px; }
  .chat { display: grid; grid-template-columns: 240px 1fr; height: 100%; min-height: 0; }
  aside { border-right: 1px solid var(--line); padding: 0.8em; overflow: auto; }
  .main { display: flex; flex-direction: column; min-height: 0; min-width: 0; }
  .bar { padding: 0.6em 1em; border-bottom: 1px solid var(--line); background: var(--bg2); }
  .bar select { max-width: 280px; }
  .sys { padding: 0.5em 1em; border-bottom: 1px solid var(--line); }
  .msgs { flex: 1; overflow: auto; padding: 1em 0; }
  .msg { max-width: 860px; margin: 0 auto 1em; padding: 0 1.5em; }
  .msg.user .pre { background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 0.6em 0.8em; margin-left: 15%; }
  .pre { white-space: pre-wrap; word-break: break-word; }
  .thinking { margin-bottom: 0.4em; border-left: 2px solid var(--line); padding-left: 0.6em; }
  .thinking summary { cursor: pointer; }
  .input { padding: 0.6em 1em; border-top: 1px solid var(--line); align-items: flex-end; }
</style>
