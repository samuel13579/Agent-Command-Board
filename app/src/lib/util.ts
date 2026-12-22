import { marked } from "marked";
import DOMPurify from "dompurify";

const BOT_COLORS: Record<string, string> = { cl: "var(--c-orange)", cx: "var(--c-green)", ag: "var(--c-blue)", hu: "var(--c-yellow)", bd: "var(--muted)" };
const PALETTE = ["var(--c-purple)", "var(--c-teal)", "var(--c-pink)", "var(--c-blue)", "var(--c-green)", "var(--c-orange)"];

export function botColor(code: string): string {
  if (BOT_COLORS[code]) return BOT_COLORS[code];
  let h = 0;
  for (const c of code) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return PALETTE[h % PALETTE.length];
}

export const KIND_LABEL: Record<string, string> = {
  HI: "joined", WK: "working", Q: "question", A: "answer", N: "note", VP: "vote", VT: "voted", DN: "done", BY: "left",
  TI: "pause", RS: "decided", H: "you", OUT: "out", RQ: "run request",
};

export function kindClass(kind: string): string {
  switch (kind) {
    case "Q": case "VP": case "TI": case "RQ": return "k-attn";
    case "DN": case "RS": return "k-good";
    case "OUT": return "k-bad";
    case "H": return "k-human";
    case "HI": case "BY": case "VT": return "k-quiet";
    default: return "";
  }
}

export function time(ts: string): string {
  return ts.length >= 4 ? `${ts.slice(0, 2)}:${ts.slice(2, 4)}` : ts;
}

const FILE_RE = /(?<![^\s("'\x60<\[])(?:[A-Za-z]:[\\/]|\/(?:Users|home|tmp|var|opt|mnt|Volumes)\/|~\/|\.{1,2}[\\/])?[\p{L}\p{N}_.-]+(?:[\\/][\p{L}\p{N}_.-]+)*\.(?:md|markdown|html?|png|jpe?g|gif|webp|bmp|svg|pdf|txt|log|json|toml|csv)(?=$|[\s.,;:!?)\]}"'\x60>])/giu;

/** Candidates only. The board checks existence before showing chips. */
export function fileLinks(text: string): string[] {
  const out = new Set<string>();
  for (const m of text.matchAll(FILE_RE)) out.add(m[0].replace(/[.,;:)]+$/, ""));
  for (const m of text.matchAll(/["'\x60]([^"'\x60\r\n]+)["'\x60]/g)) {
    const path = m[1];
    if (path.includes(" ") && !path.includes("://") && /\.(md|markdown|html?|png|jpe?g|gif|webp|bmp|svg|pdf|txt|log|json|toml|csv)$/i.test(path)) out.add(path);
  }
  return [...out];
}

export function markdown(md: string): string {
  const html = marked.parse(md, { async: false, gfm: true, breaks: false }) as string;
  return DOMPurify.sanitize(html, {
    ALLOWED_URI_REGEXP: /^(?:(?:(?:f|ht)tps?|mailto|tel|callto|sms|cid|xmpp|data|preview):|[^a-z]|[a-z+.\-]+(?:[^a-z+.\-:]|$))/i,
  });
}

export function escapeHtml(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]!);
}

export function bytes(n: number | null | undefined): string {
  if (!n) return "";
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)} GB`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(0)} MB`;
  return `${Math.round(n / 1e3)} kB`;
}

export function ago(day: string, ts: string): string {
  const d = new Date(`${day}T${ts.slice(0, 2)}:${ts.slice(2, 4)}:${ts.slice(4, 6) || "00"}`);
  const m = Math.round((Date.now() - d.getTime()) / 60000);
  if (m < 1) return "just now";
  if (m < 60) return `${m} min ago`;
  if (m < 60 * 24) return `${Math.round(m / 60)} h ago`;
  return `${Math.round(m / 1440)} d ago`;
}

export function uid(): string {
  return `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}`;
}
