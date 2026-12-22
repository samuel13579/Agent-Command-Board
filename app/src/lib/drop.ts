// Drag and drop of files from Explorer / Finder onto parts of the window (task box, chat box).
// The desktop app gets real file paths from the window's drag-drop event (HTML drop events carry no paths),
// so one listener hands each drop to the zone under the pointer. In a plain browser (demo) it does nothing.
import { getCurrentWebview } from "@tauri-apps/api/webview";

type Zone = { el: HTMLElement; onFiles: (paths: string[]) => void };
const zones = new Set<Zone>();
let started = false;

function zoneAt(x: number, y: number): Zone | undefined {
  const hit = document.elementFromPoint(x, y);
  if (!hit) return undefined;
  for (const z of zones) if (z.el.isConnected && z.el.contains(hit)) return z;
  return undefined;
}

function mark(over: Zone | undefined) {
  for (const z of zones) z.el.classList.toggle("drop-over", z === over);
}

async function start() {
  if (started) return;
  started = true;
  try {
    await getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "leave") return mark(undefined);
      // Positions are physical pixels; the page works in CSS pixels.
      const r = window.devicePixelRatio || 1;
      const z = zoneAt(p.position.x / r, p.position.y / r);
      if (p.type === "drop") {
        mark(undefined);
        if (z && p.paths.length) z.onFiles(p.paths);
      } else mark(z);
    });
  } catch {
    // Not running inside the desktop app.
  }
}

/** Svelte action: `use:dropFiles={(paths) => ...}` makes the element a drop zone (class `drop-over` while hovering). */
export function dropFiles(el: HTMLElement, onFiles: (paths: string[]) => void) {
  const z: Zone = { el, onFiles };
  zones.add(z);
  start();
  return {
    update(fn: (paths: string[]) => void) { z.onFiles = fn; },
    destroy() { zones.delete(z); el.classList.remove("drop-over"); },
  };
}

const IMAGE = /\.(png|jpe?g|gif|webp|bmp)$/i;
export const isImage = (p: string) => IMAGE.test(p);
export const baseName = (p: string) => p.split(/[\\/]/).pop() || p;

/** Adds paths not already in the list. */
export function addPaths(list: string[], paths: string[]): string[] {
  return [...list, ...paths.filter((p) => !list.includes(p))];
}

/** The reference list appended to a task so every agent opens the files itself. */
export function referenceBlock(paths: string[]): string {
  if (!paths.length) return "";
  return `\n\nReference files (dropped in by the user; open and use them, images included):\n${paths.map((p) => `- ${p}`).join("\n")}`;
}
