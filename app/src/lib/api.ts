// Typed calls into the Rust side. Shapes mirror the Rust structs (serde names).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface BoardRecord { day: string; n: number; id: string; ts: string; bot: string; kind: string; ref: string; text: string; }
export interface AgentView { code: string; name: string; state: string; detail: string; last: BoardRecord | null; usage: string | null; low: boolean; }
export interface BoardConfig { parent: string; description: string; skills: string[]; notes: string[]; agents: string[]; template: string; }
export interface BoardSummary { name: string; dir: string; project: string; paused: boolean; attention: number;
  status: "needs_you" | "blocked" | "working" | "done" | "idle";
  needs: { questions: number; votes: number; run_requests: number };
  open_tasks: number; done_today: number; headline: string; agents: AgentView[]; plan: string | null; last_activity: string | null; config: BoardConfig; }
export interface Vote {
  id: string; day: string; by: string; q: string; opts: string[]; votes: Record<string, string>; tally: [string, number][];
  status: "OPEN" | "DECIDED" | "TIE" | "NEEDS-HUMAN" | "RESOLVED"; winner: string | null; why: string; due: string | null;
  eligible: string[]; missing: string[]; pros: string[];
}
export interface Member { code: string; name: string; voter: boolean; aliases: string[]; }
export interface Roster { members: Member[]; human_name: string; }
export interface BoardViewData {
  summary: BoardSummary; days: string[]; day: string; today: string; records: BoardRecord[]; votes: Vote[];
  questions: { rec: BoardRecord; for_human: boolean }[]; run_requests: { rec: BoardRecord; dir: string; cmd: string; why: string }[];
  has_summary: boolean; roster: Roster;
}
export type Kind = "cli" | "server" | "api";
export type Cost = "subscription" | "api" | "local" | "mixed" | "free";
export interface ModelInfo { id: string; label: string; efforts: string[]; capabilities: string[]; context: number | null; size: number | null; details: string; }
export interface Found {
  id: string; name: string; kind: Kind; state: "ready" | "stopped" | "missing"; exe: string | null; version: string | null; endpoint: string | null;
  detail: string; models: ModelInfo[]; providers: string[]; verified: boolean;
}
export interface Adapter {
  id: string; name: string; kind: Kind; code: string; vendor: string; description: string; homepage: string; install: string; cost: Cost; verified: boolean;
  extends: string; uses_server: string; source: string;
  launch: { interactive: string[]; headless: string[]; model: string[]; effort: string[]; prompt_mode: string; env: Record<string, string>; permissions: PermissionMode[]; approval_patterns: string[] };
  models: { static: { id: string; label: string; efforts: string[] }[]; command: string[]; efforts: string[]; free_text_hint: string };
  server: { base_url: string; api: string; probe: string; models_path: string; chat_path: string } | null;
  providers: { id: string; name: string; env: string[]; base_url: string; homepage: string }[];
  skills: { dir: string; project_dir: string; instructions_file: string };
}
export interface PermissionMode { id: string; label: string; args: string[]; level: "ask" | "plan" | "auto" | "unsafe"; }
export interface AgentSlot { adapter: string; code: string; enabled: boolean; model: string; effort: string; endpoint: string; exe: string; }
export interface Settings {
  boards_dir: string; user_name: string; agents: AgentSlot[]; paid_policy: "block" | "warn" | "allow"; terminal: "builtin" | "external";
  theme: "dark" | "light" | "system"; font_size: number; keybindings: Record<string, string>; template: string; rules: string[];
  muted_notices: string[]; muted_boards: string[]; categories: string[];
  notifications: boolean; onboarded: boolean; endpoints: Record<string, string>; custom_servers: unknown[]; default_skills: string[];
  last_models: Record<string, string>; last_efforts: Record<string, string>; start_minimized: boolean; close_to_tray: boolean;
  last_picks: string[]; last_head: string; last_head_works: boolean; last_permissions: Record<string, string>;
  allow_risky_permissions: boolean; stale_minutes: number; approval_alerts: boolean;
  recent_docs: string[]; last_skills: Record<string, string[]>; last_notes: Record<string, string[]>;
  pulse_minutes: number; pulse_overrides: Record<string, number>;
}
export interface AppInfo { name: string; version: string; config_dir: string; settings_file: string; adapters_dir: string; templates_dir: string; skills_dir: string; notes_dir: string; os: string; acb: string | null; portable: boolean; }
export interface Pick { adapter: string; model: string; effort: string; permission: string; }
export interface DispatchRequest { board: string; task: string; picks: Pick[]; template: string; head: string; skills: string[]; notes: string[]; prompt_override: string; restart: string[]; }
export interface Outcome { agent: string; how: string; detail: string; session: number | null; }
export interface Skill { name: string; description: string; dir: string; file: string; tokens: number; installed: string[]; }
export interface Note { name: string; title: string; path: string; scope: string; tokens: number; modified: number; }
export interface TemplateInfo { name: string; description: string; source: string; text: string; customized: boolean; }
export interface Rule { id: string; label: string; text: string; default_on: boolean; }
export interface SessionInfo { id: number; title: string; board: string; agent: string; cwd: string; command: string; started: string; alive: boolean; attention: string | null; idle_secs: number; }
export interface FilePreview { path: string; kind: string; text: string; data: string; url: string; mime: string; size: number; }
export interface TrackEntry {
  board: string; id: string; task: string; task_text: string; agent: string; role: string; category: string; text: string; summary: string | null;
  try: string | null; done_text: string | null; start: string; end: string | null; minutes: number | null; fresh: number | null; tokens: number | null;
  code: string | null; status: string; rating: number | null; comment: string | null;
}
export interface AgentStat { agent: string; count: number; rated: number; avg_rating: number | null; avg_minutes: number | null; avg_fresh: number | null; by_category: { category: string; count: number; avg_rating: number | null }[]; }
export interface Notice { key: string; board: string; id: string; kind: string; title: string; body: string; }
export interface PaidInfo { agent: string; paid: boolean; reasons: string[]; billing: string; }
export interface Probe { ok: boolean; detail: string; models: ModelInfo[]; }

export const api = {
  listBoards: () => invoke<BoardSummary[]>("list_boards"),
  boardView: (name: string, day?: string) => invoke<BoardViewData>("board_view", { name, day: day ?? null }),
  post: (board: string, action: string, reference: string | null, text: string) => invoke<string>("post", { board, action, reference, text }),
  rate: (board: string, id: string, score: number, comment: string) => invoke<string>("rate", { board, id, score, comment }),
  newBoard: (project: string, name?: string) => invoke<string>("new_board", { project, name: name || null }),
  saveBoardConfig: (name: string, config: BoardConfig) => invoke<void>("save_board_config", { name, config }),
  newSubBoard: (parent: string, name: string, project: string, config: BoardConfig) => invoke<string>("new_sub_board", { parent, name, project: project || null, config }),
  trackRecord: () => invoke<{ entries: TrackEntry[]; agents: AgentStat[] }>("track_record"),
  claimSummary: (board: string, day: string) => invoke<boolean>("claim_summary", { board, day }),

  appInfo: () => invoke<AppInfo>("app_info"),
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  detect: (full: boolean) => invoke<Found[]>("detect", { full }),
  lastDetect: () => invoke<Found[]>("last_detect"),
  listAdapters: () => invoke<Adapter[]>("list_adapters"),
  listModels: (adapter: string, askTool: boolean) => invoke<ModelInfo[]>("list_models", { adapter, askTool }),
  testServer: (link: LinkServer) => invoke<Probe>("test_server", { link }),
  linkServer: (link: LinkServer) => invoke<string>("link_server", { link }),
  removeAdapter: (id: string) => invoke<void>("remove_adapter", { id }),
  adapterText: (id: string) => invoke<[string, string]>("adapter_text", { id }),
  saveAdapterText: (text: string) => invoke<string>("save_adapter_text", { text }),
  paidLines: () => invoke<string[]>("paid_lines"),

  previewPrompt: (req: DispatchRequest) => invoke<{ agent: string; text: string; tokens: number }[]>("preview_prompt", { req }),
  paidCheck: (agents: string[]) => invoke<PaidInfo[]>("paid_check", { agents }),
  dispatch: (req: DispatchRequest, confirmPaid: boolean) => invoke<{ task_id: string; outcomes: Outcome[] }>("dispatch", { req, confirmPaid }),
  cancelPlan: (board: string) => invoke<void>("cancel_plan", { board }),
  runRequest: (board: string, id: string) => invoke<Outcome>("run_request", { board, id }),
  demoSetup: (name?: string) => invoke<string>("demo_setup", { name: name || null }),

  listSkills: () => invoke<Skill[]>("list_skills"),
  readSkill: (name: string) => invoke<[string, string]>("read_skill", { name }),
  saveSkill: (name: string, description: string, body: string) => invoke<string>("save_skill", { name, description, body }),
  deleteSkill: (name: string) => invoke<void>("delete_skill", { name }),
  importSkill: (path: string) => invoke<string>("import_skill", { path }),
  installSkill: (name: string, adapter: string, on: boolean) => invoke<void>("install_skill", { name, adapter, on }),
  listNotes: (board?: string) => invoke<Note[]>("list_notes", { board: board ?? null }),
  saveNote: (name: string, text: string) => invoke<string>("save_note", { name, text }),
  deleteNote: (path: string) => invoke<void>("delete_note", { path }),
  savePastedImage: (bytes: Uint8Array) => invoke<string>("save_pasted_image", bytes),
  takeScreenshot: () => invoke<void>("take_screenshot"),
  listTemplates: (board?: string) => invoke<{ templates: TemplateInfo[]; rules: Rule[]; variables: [string, string][] }>("list_templates", { board: board ?? null }),
  getTemplate: (name: string, board?: string, agent?: string) => invoke<TemplateInfo>("get_template", { name, board: board ?? null, agent: agent ?? null }),
  saveTemplate: (name: string, text: string, board?: string, agent?: string) => invoke<string>("save_template", { name, text, board: board ?? null, agent: agent ?? null }),
  resetTemplate: (name: string, board?: string, agent?: string) => invoke<void>("reset_template", { name, board: board ?? null, agent: agent ?? null }),
  saveRule: (rule: Rule) => invoke<void>("save_rule", { rule }),
  renderTemplate: (text: string, vars: Record<string, string>) => invoke<[string, number]>("render_template", { text, vars }),
  resolveBoardLinks: (board: string, paths: string[]) => invoke<Record<string, string>>("resolve_board_links", { board, paths }),
  previewFile: (path: string, board?: string) => invoke<FilePreview>("preview_file", { path, board: board || null }),

  ptySpawn: (spec: Record<string, unknown>) => invoke<SessionInfo>("pty_spawn", { spec }),
  ptyShell: (cwd: string, board: string) => invoke<SessionInfo>("pty_shell", { cwd, board }),
  ptyWrite: (id: number, data: string) => invoke<void>("pty_write", { id, data }),
  ptyResize: (id: number, cols: number, rows: number) => invoke<void>("pty_resize", { id, cols, rows }),
  ptyKill: (id: number) => invoke<void>("pty_kill", { id }),
  ptyPopOut: (id: number) => invoke<string>("pty_pop_out", { id }),
  ptyList: () => invoke<SessionInfo[]>("pty_list"),
  ptyScrollback: (id: number) => invoke<string>("pty_scrollback", { id }),
  openOsTerminal: (cwd: string) => invoke<string>("open_os_terminal", { cwd }),
  quit: () => invoke<void>("quit_app"),

  planAsk: (req: { agent: string; text: string; cwd: string; confirm_paid: boolean }) => invoke<PlanReply>("plan_ask", { req }),
  chatSend: (req: ChatRequest) => invoke<void>("chat_send", { req }),
  chatStop: (id: string) => invoke<void>("chat_stop", { id }),
  chatSave: (id: string, chat: unknown) => invoke<void>("chat_save", { id, chat }),
  chatList: () => invoke<{ id: string; title: string; model: string; server: string; modified: number }[]>("chat_list"),
  chatLoad: (id: string) => invoke<SavedChat>("chat_load", { id }),
  chatDelete: (id: string) => invoke<void>("chat_delete", { id }),
};

export interface PlanReply { text: string; seconds: number; tokens_in: number; tokens_out: number; }
export interface LinkServer { name: string; base_url: string; api: "ollama" | "openai"; key_env: string; paid: boolean; }
export interface ChatMsg { role: "user" | "assistant" | "system"; content: string; files?: string[]; thinking?: string; seconds?: number; tokens?: number | null; }
export interface ChatRequest { id: string; server: string; provider: string; model: string; effort: string; messages: { role: string; content: string; files?: string[] }[]; system: string; confirm_paid: boolean; }
export interface SavedChat { id: string; title: string; server: string; provider: string; model: string; effort: string; system: string; messages: ChatMsg[]; }

export function on<T>(event: string, f: (payload: T) => void): Promise<UnlistenFn> {
  return listen<T>(event, (e) => f(e.payload));
}

/** Error text from a failed invoke. */
export function errText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
