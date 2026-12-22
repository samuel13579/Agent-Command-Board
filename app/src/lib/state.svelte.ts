// Shared window state (Svelte 5 runes in a module).
import { api, errText, type Adapter, type AppInfo, type BoardSummary, type Found, type SessionInfo, type Settings } from "./api";

export type ViewName = "board" | "plan" | "chat" | "models" | "library" | "prompts" | "track" | "settings" | "help";
export type FocusKind = "question" | "vote" | "runreq" | "record" | "needs";
export interface FocusTarget { board: string; kind: FocusKind; id?: string; seq: number; }

export interface Toast { id: number; text: string; kind: "info" | "ok" | "warn" | "error"; action?: { label: string; run: () => void }; key?: string }

export const app = $state({
  view: "board" as ViewName,
  board: "" as string,
  boards: [] as BoardSummary[],
  settings: null as Settings | null,
  info: null as AppInfo | null,
  adapters: [] as Adapter[],
  found: [] as Found[],
  detecting: false,
  sessions: [] as SessionInfo[],
  activeSession: 0,
  termOpen: false,
  /** Bumped only when you ask for a terminal (tab click, open the dock, Open terminal): the terminal then takes the keyboard. Nothing automatic bumps it. */
  termFocus: 0,
  termHeight: 320,
  toasts: [] as Toast[],
  preview: "" as string,
  previewBoard: "" as string,
  previewRef: "" as string,
  setup: false,
  helpKeys: false,
  boardsTick: 0,
  chatTarget: null as null | { server: string; model: string },
  focusTarget: null as null | FocusTarget,
  prefillTask: "",
  confirm: null as null | { text: string; yes: string; no: string; danger: boolean; done: (ok: boolean) => void },
});

/** A yes/no box whose default (Enter, Escape, clicking outside) is No. */
export function ask(text: string, opts: { yes?: string; no?: string; danger?: boolean } = {}): Promise<boolean> {
  return new Promise((resolve) => {
    app.confirm = { text, yes: opts.yes ?? "Yes", no: opts.no ?? "No", danger: opts.danger ?? false, done: (ok) => { app.confirm = null; resolve(ok); } };
  });
}

/** Leaves a page (Models, Library...) and goes back to the board. */
export function closeView() {
  app.view = "board";
}

/** Opens the terminal dock on a tab (and its board). */
export function showSession(id: number) {
  const s = app.sessions.find((x) => x.id === id);
  if (s?.board && app.boards.some((b) => b.name === s.board)) app.board = s.board;
  app.activeSession = id;
  app.termOpen = true;
  app.termFocus++;
}

/** Tabs whose agent waits for you to approve something. */
export function waiting() {
  return app.sessions.filter((s) => s.attention);
}

let focusSeq = 1;
/** Opens a board and jumps directly to a specific question, vote, run request, or record. */
export function focusBoardItem(board: string, kind: FocusKind, id?: string) {
  if (board && app.boards.some((b) => b.name === board)) app.board = board;
  app.view = "board";
  app.focusTarget = { board: board || app.board, kind, id, seq: focusSeq++ };
}

/** Opens the highest-priority thing waiting on the user for a board. */
export function openBoardAttention(b: BoardSummary) {
  const approval = waiting().find((s) => s.board === b.name);
  if (approval) {
    showSession(approval.id);
    return;
  }
  if (b.needs?.votes || b.paused) {
    focusBoardItem(b.name, "vote");
    return;
  }
  if (b.needs?.questions) {
    focusBoardItem(b.name, "question");
    return;
  }
  if (b.needs?.run_requests) {
    focusBoardItem(b.name, "runreq");
    return;
  }
  app.board = b.name;
  app.view = "board";
}

let toastId = 1;
export function toast(text: string, kind: Toast["kind"] = "info", action?: Toast["action"], ms = 5000, key?: string) {
  const id = toastId++;
  app.toasts.push({ id, text, kind, action, key });
  setTimeout(() => dismiss(id), kind === "error" ? Math.max(ms, 9000) : ms);
}
export function dismiss(id: number) {
  const i = app.toasts.findIndex((t) => t.id === id);
  if (i >= 0) app.toasts.splice(i, 1);
}
export function fail(e: unknown) {
  toast(errText(e), "error");
}

export async function refreshBoards() {
  try {
    app.boards = await api.listBoards();
    if (!app.board || !app.boards.some((b) => b.name === app.board)) {
      app.board = app.boards[0]?.name ?? "";
    }
    app.boardsTick++;
  } catch (e) {
    fail(e);
  }
}

export async function refreshSessions() {
  app.sessions = await api.ptyList();
  // An approval you already answered: drop its toast.
  app.toasts = app.toasts.filter((t) => !t.key?.startsWith("approve:") || app.sessions.some((s) => `approve:${s.id}` === t.key && s.attention));
}

export async function loadAll() {
  const [s, info, ad] = await Promise.all([api.getSettings(), api.appInfo(), api.listAdapters()]);
  app.settings = s;
  app.info = info;
  app.adapters = ad;
  applyTheme();
  app.found = await api.lastDetect();
  await refreshBoards();
  await refreshSessions();
  if (!s.onboarded) app.setup = true;
}

export async function detect(full = false) {
  app.detecting = true;
  try {
    app.found = await api.detect(full);
  } catch (e) {
    fail(e);
  } finally {
    app.detecting = false;
  }
}

export async function saveSettings(patch: Partial<Settings>) {
  if (!app.settings) return;
  const next = { ...$state.snapshot(app.settings), ...patch } as Settings;
  try {
    await api.saveSettings(next);
    app.settings = next;
    applyTheme();
  } catch (e) {
    fail(e);
  }
}

/** Remembers a document so the dispatch panel can offer it again (newest first, 12 kept). */
export function rememberDocs(paths: string[]) {
  const cur = app.settings?.recent_docs ?? [];
  const add = paths.map((p) => p.trim()).filter(Boolean);
  if (!add.length) return;
  const next = [...add, ...cur.filter((x) => !add.includes(x))].slice(0, 12);
  if (JSON.stringify(next) !== JSON.stringify(cur)) saveSettings({ recent_docs: next });
}

export function applyTheme() {
  const s = app.settings;
  if (!s) return;
  const dark = s.theme === "system" ? window.matchMedia("(prefers-color-scheme: dark)").matches : s.theme !== "light";
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  document.documentElement.style.setProperty("--font-size", `${s.font_size || 14}px`);
}

/** Agents the user can dispatch: found on this computer and not turned off. */
export function usableAgents(): { adapter: Adapter; found: Found }[] {
  const slots = app.settings?.agents ?? [];
  return app.adapters
    .filter((a) => a.kind === "cli")
    .map((a) => ({ adapter: a, found: app.found.find((f) => f.id === a.id) }))
    .filter((x): x is { adapter: Adapter; found: Found } => !!x.found && x.found.state === "ready")
    .filter((x) => !x.adapter.uses_server || app.found.some((f) => f.id === x.adapter.uses_server && f.state === "ready"))
    .filter((x) => {
      const slot = slots.find((s) => s.adapter === x.adapter.id);
      return slot ? slot.enabled : true;
    });
}

export function openPreview(path: string, board = "", ref = "") {
  app.preview = path;
  app.previewBoard = board;
  app.previewRef = ref;
}
