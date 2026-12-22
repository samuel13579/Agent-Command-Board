import type { AgentView, BoardSummary, SessionInfo } from "./api";

export type BoardStatus = BoardSummary["status"];

export interface StatusMeta {
  status: BoardStatus;
  label: string;
  short: string;
  description: string;
  rank: number;
  color: string;
}

export const BOARD_STATUSES: StatusMeta[] = [
  {
    status: "needs_you",
    label: "Needs you",
    short: "Needs you",
    description: "Waiting on your input: a question, a paused vote, a run request, or a terminal approval.",
    rank: 0,
    color: "var(--c-yellow)",
  },
  {
    status: "blocked",
    label: "Blocked",
    short: "Blocked",
    description: "An agent stopped or ran out of quota while work is still unfinished.",
    rank: 1,
    color: "var(--c-red)",
  },
  {
    status: "working",
    label: "In progress",
    short: "Working",
    description: "At least one agent is active or waiting on the board, or a team plan is running.",
    rank: 2,
    color: "var(--c-green)",
  },
  {
    status: "done",
    label: "Done today",
    short: "Done",
    description: "Work finished today and nothing is left open.",
    rank: 3,
    color: "var(--c-blue)",
  },
  {
    status: "idle",
    label: "Idle",
    short: "Idle",
    description: "No active or finished work today.",
    rank: 4,
    color: "var(--faint)",
  },
];

export const STATUS_META: Record<BoardStatus, StatusMeta> = Object.fromEntries(
  BOARD_STATUSES.map((m) => [m.status, m]),
) as Record<BoardStatus, StatusMeta>;

export const AGENT_STATE_META: Record<string, { label: string; color: string }> = {
  here: { label: "active", color: "var(--c-green)" },
  listening: { label: "waiting", color: "var(--c-teal)" },
  done: { label: "done", color: "var(--c-blue)" },
  quiet: { label: "quiet 20m+", color: "var(--c-yellow)" },
  out: { label: "out of quota", color: "var(--c-red)" },
  left: { label: "left", color: "var(--muted)" },
  away: { label: "away", color: "var(--muted)" },
  absent: { label: "absent", color: "var(--line)" },
};

/** Approvals waiting in a terminal are UI-only and promote any board to needs_you. */
export function effectiveStatus(b: BoardSummary, approvalCount: number): BoardStatus {
  if (approvalCount > 0) return "needs_you";
  if (b.status && b.status in STATUS_META) return b.status;
  if (b.attention > 0 || b.paused) return "needs_you";
  return "idle";
}

export function statusRank(status: BoardStatus): number {
  return STATUS_META[status]?.rank ?? 4;
}

export function boardHeadline(b: BoardSummary, approvalSessions: SessionInfo[]): string {
  if (approvalSessions.length > 0) {
    const first = approvalSessions[0];
    const who = first.agent || first.title;
    return approvalSessions.length === 1
      ? `${who}: waiting for terminal approval`
      : `${approvalSessions.length} terminals waiting for approval`;
  }
  if (b.headline) return b.headline;
  if (b.plan) return "plan waiting for head";
  return "";
}

export function boardTooltip(b: BoardSummary, approvalCount: number): string {
  const st = effectiveStatus(b, approvalCount);
  const meta = STATUS_META[st];
  const parts: string[] = [`${b.name} — ${meta.label}`];

  const needBits: string[] = [];
  if (approvalCount > 0) needBits.push(`${approvalCount} approval${approvalCount === 1 ? "" : "s"}`);
  if (b.needs?.votes) needBits.push(`${b.needs.votes} paused vote${b.needs.votes === 1 ? "" : "s"}`);
  else if (b.paused) needBits.push("paused vote");
  if (b.needs?.questions) needBits.push(`${b.needs.questions} question${b.needs.questions === 1 ? "" : "s"}`);
  if (b.needs?.run_requests) needBits.push(`${b.needs.run_requests} run request${b.needs.run_requests === 1 ? "" : "s"}`);
  if (needBits.length) parts.push(`Needs you: ${needBits.join(", ")}`);

  const countBits: string[] = [];
  if (b.open_tasks > 0) countBits.push(`${b.open_tasks} open`);
  if (b.done_today > 0) countBits.push(`${b.done_today} done today`);
  if (countBits.length) parts.push(countBits.join(" · "));

  if (b.headline) parts.push(b.headline);
  if (b.config.description) parts.push(b.config.description);
  return parts.join("\n");
}

export function agentChipCode(a: AgentView): string {
  if (a.code && a.code.length <= 3) return a.code;
  const clean = a.name.replace(/[^a-zA-Z0-9]/g, "");
  return (clean.slice(0, 2) || a.name.slice(0, 2) || "?").toLowerCase();
}
