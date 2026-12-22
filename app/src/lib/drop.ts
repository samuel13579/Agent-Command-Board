// Drag and drop of files from Explorer / Finder onto parts of the window (task box, chat box), and pasting pictures.
// The desktop app gets real file paths from the window's drag-drop event (HTML drop events carry no paths),
// so one listener hands each drop to the zone under the pointer. In a plain browser (demo) it does nothing.
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "./api";
import { fail, toast } from "./state.svelte";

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

// Small pictures for the chips of images pasted in this session (path -> object URL).
const thumbs = new Map<string, string>();
export const thumbOf = (p: string) => thumbs.get(p) ?? "";

/** Pictures in a paste. A copy that also carries text (a cell, a paragraph) is a text paste, so it gives none. */
function pastedImages(e: ClipboardEvent): File[] {
  const d = e.clipboardData;
  if (!d || d.getData("text/plain")) return [];
  return [...d.files].filter((f) => f.type.startsWith("image/"));
}

/**
 * Svelte action: `use:pasteImages={(paths) => ...}`. Pasting a screenshot or a copied image inside the element saves it
 * as a temporary file and hands over the path; pasting text works as always.
 */
export function pasteImages(el: HTMLElement, onImages: (paths: string[]) => void) {
  let cb = onImages;
  const onPaste = async (e: ClipboardEvent) => {
    const images = pastedImages(e);
    if (!images.length) return;
    e.preventDefault();
    e.stopPropagation();
    // The view can change while the file is written: the picture goes to the box it was pasted into.
    const give = cb;
    try {
      const paths: string[] = [];
      for (const f of images) {
        const p = await api.savePastedImage(new Uint8Array(await f.arrayBuffer()));
        thumbs.set(p, URL.createObjectURL(f));
        paths.push(p);
      }
      give(paths);
    } catch (err) { fail(err); }
  };
  // Capture phase: runs before the terminal's own paste handler.
  el.addEventListener("paste", onPaste, true);
  return {
    update(fn: (paths: string[]) => void) { cb = fn; },
    destroy() { el.removeEventListener("paste", onPaste, true); },
  };
}

/** Paths as text for a message or a terminal; quoted when they hold spaces. */
export const pathText = (paths: string[]) => paths.map((p) => (/\s/.test(p) ? `"${p}"` : p)).join(" ");

/** Adds pasted picture paths to the end of a message. */
export const appendPaths = (text: string, paths: string[]) => `${text}${text && !/\s$/.test(text) ? " " : ""}${pathText(paths)} `;

/** Opens the system's area screenshot tool and puts the cursor in `box`, so the next Ctrl+V lands there. */
export async function screenshotFor(box: HTMLElement | undefined) {
  box?.focus();
  try {
    await api.takeScreenshot();
    toast(`Select an area, then press ${/mac/i.test(navigator.platform) ? "⌘V" : "Ctrl+V"} here to attach it.`, "ok", undefined, 8000);
  } catch (e) { fail(e); }
}

/** Adds paths not already in the list. */
export function addPaths(list: string[], paths: string[]): string[] {
  return [...list, ...paths.filter((p) => !list.includes(p))];
}

/** The reference list appended to a task so every agent opens the files itself. */
export function referenceBlock(paths: string[]): string {
  if (!paths.length) return "";
  return `\n\nReference files (added by the user; open and use them, images included):\n${paths.map((p) => `- ${p}`).join("\n")}`;
}
