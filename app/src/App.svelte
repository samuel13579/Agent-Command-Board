<script lang="ts">
  import { onMount } from "svelte";
  import { api, on, type Notice, type Outcome } from "./lib/api";
  import { app, loadAll, refreshBoards, refreshSessions, toast, detect, applyTheme, closeView, focusBoardItem, showSession, type ViewName } from "./lib/state.svelte";
  import { handleKey, onAction } from "./lib/keys";
  import Sidebar from "./components/Sidebar.svelte";
  import Terminals from "./components/Terminals.svelte";
  import Toasts from "./components/Toasts.svelte";
  import Preview from "./components/Preview.svelte";
  import Setup from "./components/Setup.svelte";
  import Hotkeys from "./components/Hotkeys.svelte";
  import Confirm from "./components/Confirm.svelte";
  import BoardView from "./views/BoardView.svelte";
  import ChatView from "./views/ChatView.svelte";
  import PlanView from "./views/PlanView.svelte";
  import ModelsView from "./views/ModelsView.svelte";
  import LibraryView from "./views/LibraryView.svelte";
  import PromptsView from "./views/PromptsView.svelte";
  import TrackView from "./views/TrackView.svelte";
  import SettingsView from "./views/SettingsView.svelte";
  import HelpView from "./views/HelpView.svelte";

  let ready = $state(false);
  let loadError = $state("");

  onMount(() => {
    const offs: Array<() => void> = [];
    const go = (v: ViewName) => () => (app.view = v);
    for (const v of ["board", "chat", "models", "library", "prompts", "track", "settings"] as ViewName[]) offs.push(onAction(`view.${v}`, go(v)));
    offs.push(onAction("help", () => (app.helpKeys = !app.helpKeys)));
    offs.push(onAction("refresh", () => refreshBoards()));
    offs.push(onAction("terminal.toggle", () => { app.termOpen = !app.termOpen; if (app.termOpen) app.termFocus++; }));
    offs.push(onAction("board.next", () => step(1)));
    offs.push(onAction("board.prev", () => step(-1)));

    const unlisten: Promise<() => void>[] = [
      on("boards-changed", () => refreshBoards()),
      on("detected", async () => (app.found = await api.lastDetect())),
      on("pty-list", () => refreshSessions()),
      on<number>("pty-exit", () => refreshSessions()),
      on<Notice>("notice", (n) => {
        if (n.kind === "approval") {
          toast(`${n.title}: ${n.body}`, "warn", { label: "Open terminal", run: () => showSession(Number(n.id)) }, 60000, `approve:${n.id}`);
          return;
        }
        const label =
          n.kind === "question" ? "Answer" :
          n.kind === "vote" ? "Decide" :
          n.kind === "runreq" ? "Review" :
          "Show";
        toast(`${n.title}: ${n.body}`, n.kind === "done" ? "ok" : "warn", {
          label,
          run: () => {
            if (n.kind === "question" || n.kind === "vote" || n.kind === "runreq") {
              focusBoardItem(n.board, n.kind, n.id || undefined);
            } else if (n.id) {
              focusBoardItem(n.board, "record", n.id);
            } else {
              app.board = n.board;
              app.view = "board";
            }
          },
        }, 8000);
      }),
      on<[string, string, Outcome[]]>("plan-started", ([board, status, outs]) => {
        toast(`${board}: ${status}. Started ${outs.filter((o) => o.how === "launch").map((o) => o.agent).join(", ") || "nobody"}.`, "ok");
      }),
    ];
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", applyTheme);

    loadAll()
      .then(() => {
        ready = true;
        if (!app.found.length) detect(false);
      })
      .catch((e) => (loadError = String(e)));

    return () => {
      offs.forEach((f) => f());
      unlisten.forEach((p) => p.then((f) => f()));
      mq.removeEventListener("change", applyTheme);
    };
  });

  function step(d: number) {
    if (!app.boards.length) return;
    const i = app.boards.findIndex((b) => b.name === app.board);
    app.board = app.boards[(i + d + app.boards.length) % app.boards.length].name;
    app.view = "board";
  }

  function onkeydown(e: KeyboardEvent) {
    if (app.setup) return;
    // Escape leaves a page and goes back to the board (unless a dialog, drawer, or the terminal has the key).
    if (e.key === "Escape" && app.view !== "board" && !app.preview && !app.confirm && !app.helpKeys && !document.querySelector(".modal") && !document.querySelector(".drawer") && !(e.target as HTMLElement)?.closest?.(".xterm")) {
      closeView();
      return;
    }
    handleKey(e);
  }

  const TITLES: Record<string, string> = { plan: "Plan a task", chat: "Chat", models: "Models & agents", library: "Library", prompts: "Prompts", track: "Track record", settings: "Settings", help: "Getting started" };
</script>

<svelte:window {onkeydown} />

{#if loadError}
  <div class="empty">Could not start: {loadError}</div>
{:else if !ready}
  <div class="empty">Loading…</div>
{:else}
  <div class="shell" style:--term-h={app.termOpen ? `${app.termHeight}px` : "34px"}>
    <Sidebar />
    <main>
      <section class="view" class:paged={app.view !== "board"}>
        {#if app.view !== "board"}
          <div class="viewbar">
            <button class="outline small back" onclick={closeView} title="Back to the board (Esc)">← {app.board || "Boards"}</button>
            <span class="muted small">/ {TITLES[app.view] ?? app.view}</span>
            <button class="outline small closex" onclick={closeView} title="Close (Esc)" aria-label="Close">✕</button>
          </div>
        {/if}
        <div class="viewbody">
        {#if app.view === "board"}<BoardView />
        {:else if app.view === "plan"}<PlanView />
        {:else if app.view === "chat"}<ChatView />
        {:else if app.view === "models"}<ModelsView />
        {:else if app.view === "library"}<LibraryView />
        {:else if app.view === "prompts"}<PromptsView />
        {:else if app.view === "track"}<TrackView />
        {:else if app.view === "settings"}<SettingsView />
        {:else if app.view === "help"}<HelpView />
        {/if}
        </div>
      </section>
      <Terminals />
    </main>
  </div>
  {#if app.preview}<Preview />{/if}
  {#if app.setup}<Setup />{/if}
  {#if app.helpKeys}<Hotkeys />{/if}
  <Confirm />
{/if}
<Toasts />

<style>
  .shell { display: grid; grid-template-columns: var(--side-w, 250px) 1fr; height: 100vh; }
  main { display: grid; grid-template-rows: 1fr var(--term-h); min-width: 0; min-height: 0; }
  .view { min-height: 0; min-width: 0; overflow: hidden; display: flex; flex-direction: column; }
  .viewbody { flex: 1; min-height: 0; overflow: hidden; }
  .viewbar { display: flex; align-items: center; gap: 0.4em; padding: 0.25em 0.5em 0.25em 0.6em; border-bottom: 1px solid var(--line); background: var(--bg2); flex: none; }
  .viewbar .back { color: var(--accent); }
  .closex { margin-left: auto; font-size: 1.05em; padding: 0.1em 0.55em; }
  .closex:hover { background: var(--panel); color: var(--text); }
</style>
