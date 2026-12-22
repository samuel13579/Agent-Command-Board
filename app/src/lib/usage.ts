import type { AgentView, BoardRecord, Settings } from "./api";
import { KIND_LABEL } from "./util";

export interface ParsedUsage {
  low: boolean;
  tokens: string | null;
  fresh: string | null;
  out: string | null;
  ctxLeft: number | null;
  limitLeft: number | null;
  weekLeft: number | null;
  limitUsed: string | null;
  codeAdd: number | null;
  codeDel: number | null;
  model: string | null;
  raw: string;
  stale: boolean;
  recordId?: string;
  ts?: string;
}

function parsePct(val: string | undefined): number | null {
  if (!val || val === "?") return null;
  const cleaned = val.replace(/%$/, "").trim();
  const n = Number(cleaned);
  if (!Number.isFinite(n)) return null;
  return Math.max(0, Math.min(100, Math.round(n)));
}

function cleanVal(val: string | undefined): string | null {
  if (!val || val === "?") return null;
  return val;
}

/** Parses `usage:` or `usage LOW:` lines produced by `acb-core::usage::Usage::line`. */
export function parseUsage(
  raw: string | null | undefined,
  stale = false,
  meta?: { recordId?: string; ts?: string },
): ParsedUsage | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed.startsWith("usage:") && !trimmed.startsWith("usage LOW:")) return null;

  const low = trimmed.startsWith("usage LOW:");
  const kv: Record<string, string> = {};
  for (const part of trimmed.split(/\s+/)) {
    const eq = part.indexOf("=");
    if (eq > 0) {
      kv[part.slice(0, eq)] = part.slice(eq + 1);
    }
  }

  let codeAdd: number | null = null;
  let codeDel: number | null = null;
  if (kv.code) {
    const m = kv.code.match(/^\+?(-?\d+)\/-?(\d+)$/);
    if (m) {
      codeAdd = Number(m[1]);
      codeDel = Number(m[2]);
    }
  }

  return {
    low,
    tokens: cleanVal(kv.tokens),
    fresh: cleanVal(kv.fresh),
    out: cleanVal(kv.out),
    ctxLeft: parsePct(kv.ctx_left),
    limitLeft: parsePct(kv.limit_left),
    weekLeft: parsePct(kv.week_left),
    limitUsed: cleanVal(kv.limit_used),
    codeAdd,
    codeDel,
    model: cleanVal(kv.model),
    raw: trimmed,
    stale,
    recordId: meta?.recordId,
    ts: meta?.ts,
  };
}

/** Latest usage for an agent: active session usage first, else most recent usage note in the loaded day's log. */
export function findLatestUsage(agent: AgentView, records: BoardRecord[]): ParsedUsage | null {
  if (agent.usage) {
    const parsed = parseUsage(agent.usage, false);
    if (parsed) return parsed;
  }
  for (let i = records.length - 1; i >= 0; i--) {
    const r = records[i];
    if (r.bot === agent.code && r.kind === "N" && (r.text.startsWith("usage:") || r.text.startsWith("usage LOW:"))) {
      const parsed = parseUsage(r.text, true, { recordId: r.id, ts: r.ts });
      if (parsed) return parsed;
    }
  }
  return null;
}

/** All parsed usage entries for an agent in reverse chronological order (newest first). */
export function usageHistory(code: string, records: BoardRecord[]): ParsedUsage[] {
  const out: ParsedUsage[] = [];
  for (let i = records.length - 1; i >= 0; i--) {
    const r = records[i];
    if (r.bot === code && r.kind === "N" && (r.text.startsWith("usage:") || r.text.startsWith("usage LOW:"))) {
      const parsed = parseUsage(r.text, false, { recordId: r.id, ts: r.ts });
      if (parsed) out.push(parsed);
    }
  }
  return out;
}

/** Infers the active or configured model for an agent card. */
export function inferModel(
  agent: AgentView,
  usage: ParsedUsage | null,
  records: BoardRecord[],
  settings: Settings | null,
): string | null {
  if (usage?.model) return usage.model;

  for (let i = records.length - 1; i >= 0; i--) {
    const r = records[i];
    if (r.bot === agent.code && r.kind === "HI") {
      const first = r.text.split(";")[0]?.trim() ?? "";
      if (
        first &&
        first.length <= 48 &&
        first.toLowerCase() !== "hi" &&
        first.split(/\s+/).length <= 4
      ) {
        return first;
      }
      break;
    }
  }

  const lastModel = settings?.last_models?.[agent.name]?.trim();
  if (lastModel) return lastModel;

  const slotModel = settings?.agents.find((s) => s.adapter === agent.name)?.model?.trim();
  if (slotModel) return slotModel;

  return null;
}

/** Strips trailing dated snapshot tags like `-20250929` for compact badges while keeping full name in tooltips. */
export function shortModel(model: string | null): string {
  if (!model) return "default";
  const withoutProvider = model.includes("/") ? model.split("/").pop() ?? model : model;
  return withoutProvider.replace(/-\d{8}$/, "");
}

/** Finds the latest non-usage board record for an agent to show what task it is doing. */
export function inferTask(agent: AgentView, records: BoardRecord[]): { kind: string; text: string } {
  const isUsage = (r: BoardRecord) =>
    r.kind === "N" && (r.text.startsWith("usage:") || r.text.startsWith("usage LOW:"));

  let fallback: BoardRecord | null = null;
  for (let i = records.length - 1; i >= 0; i--) {
    const r = records[i];
    if (r.bot !== agent.code || isUsage(r)) continue;
    if (!fallback) fallback = r;
    if (["WK", "DN", "Q", "N", "RQ", "OUT"].includes(r.kind)) {
      return { kind: KIND_LABEL[r.kind] ?? r.kind, text: r.text };
    }
  }

  const chosen = fallback ?? (agent.last && !isUsage(agent.last) ? agent.last : null);
  if (chosen) {
    return { kind: KIND_LABEL[chosen.kind] ?? chosen.kind, text: chosen.text };
  }
  return { kind: agent.state, text: agent.detail };
}

export function limitTone(leftPct: number | null): "ok" | "warn" | "bad" | "unknown" {
  if (leftPct == null) return "unknown";
  if (leftPct <= 15) return "bad";
  if (leftPct <= 35) return "warn";
  return "ok";
}
