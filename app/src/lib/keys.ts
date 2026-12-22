// Hotkeys: defaults, the user's overrides (Settings > Hotkeys) and a small registry of actions.
import { app } from "./state.svelte";

export const ACTIONS: { id: string; label: string; key: string }[] = [
  { id: "help", label: "Show hotkeys", key: "F1" },
  { id: "refresh", label: "Refresh", key: "F5" },
  { id: "dispatch.focus", label: "Type a task to dispatch", key: "Ctrl+D" },
  { id: "message.focus", label: "Type a message to the board", key: "Ctrl+M" },
  { id: "log.search", label: "Filter the board log", key: "Ctrl+F" },
  { id: "preview.latest", label: "Open the newest linked file", key: "Ctrl+O" },
  { id: "board.next", label: "Next board", key: "Alt+ArrowDown" },
  { id: "board.prev", label: "Previous board", key: "Alt+ArrowUp" },
  { id: "terminal.toggle", label: "Show or hide terminals", key: "Ctrl+`" },
  { id: "terminal.shell", label: "New shell tab in the project", key: "Ctrl+Shift+T" },
  { id: "view.board", label: "Boards", key: "Ctrl+1" },
  { id: "view.chat", label: "Chat", key: "Ctrl+2" },
  { id: "view.models", label: "Models & agents", key: "Ctrl+3" },
  { id: "view.library", label: "Library", key: "Ctrl+4" },
  { id: "view.prompts", label: "Prompts", key: "Ctrl+5" },
  { id: "view.track", label: "Track record", key: "Ctrl+6" },
  { id: "view.settings", label: "Settings", key: "Ctrl+," },
];

export function keyOf(id: string): string {
  return app.settings?.keybindings?.[id] || ACTIONS.find((a) => a.id === id)?.key || "";
}

/** "Ctrl+Shift+K" for a key event (modifiers in a fixed order). */
export function combo(e: KeyboardEvent): string {
  const k = e.key === " " ? "Space" : e.key.length === 1 ? e.key.toUpperCase() : e.key;
  if (["Control", "Shift", "Alt", "Meta"].includes(k)) return "";
  const mods = [e.ctrlKey && "Ctrl", e.metaKey && "Meta", e.altKey && "Alt", e.shiftKey && k.length > 1 && "Shift"].filter(Boolean);
  // Shift with a printable key is part of the character (Ctrl+Shift+T comes in as "T" with shift).
  if (e.shiftKey && k.length === 1 && (e.ctrlKey || e.altKey || e.metaKey)) mods.push("Shift");
  const order = ["Ctrl", "Meta", "Alt", "Shift"];
  mods.sort((a, b) => order.indexOf(a as string) - order.indexOf(b as string));
  return [...mods, k].join("+");
}

const handlers = new Map<string, () => void>();
export function onAction(id: string, f: () => void): () => void {
  handlers.set(id, f);
  return () => {
    if (handlers.get(id) === f) handlers.delete(id);
  };
}

export function handleKey(e: KeyboardEvent): boolean {
  const c = combo(e);
  if (!c) return false;
  const norm = (s: string) => s.replace(/\s+/g, "").toLowerCase();
  for (const a of ACTIONS) {
    if (norm(keyOf(a.id)) === norm(c)) {
      const h = handlers.get(a.id);
      if (h) {
        e.preventDefault();
        h();
        return true;
      }
    }
  }
  return false;
}
