// Persistent drag-to-resize helpers and Svelte action (pointer + keyboard + double-click reset).

const STORAGE_PREFIX = "acb.size.";

function clampRange(value: number, min: number, max: number): number {
  const hi = Math.max(min, max);
  return Math.round(Math.min(Math.max(min, value), hi));
}

export function loadSize(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = localStorage.getItem(STORAGE_PREFIX + key);
    if (raw === null) return clampRange(fallback, min, max);
    const n = Number(raw);
    if (!Number.isFinite(n)) return clampRange(fallback, min, max);
    return clampRange(n, min, max);
  } catch {
    return clampRange(fallback, min, max);
  }
}

export function loadOptionalSize(key: string, min: number, max: number): number | null {
  try {
    const raw = localStorage.getItem(STORAGE_PREFIX + key);
    if (raw === null) return null;
    const n = Number(raw);
    if (!Number.isFinite(n)) return null;
    return clampRange(n, min, max);
  } catch {
    return null;
  }
}

export function saveSize(key: string, value: number): void {
  try {
    localStorage.setItem(STORAGE_PREFIX + key, String(Math.round(value)));
  } catch {
    // Ignore storage quota or privacy errors.
  }
}

export function clearSize(key: string): void {
  try {
    localStorage.removeItem(STORAGE_PREFIX + key);
  } catch {
    // Ignore storage errors.
  }
}

export interface ResizeHandleOptions {
  key: string;
  axis: "x" | "y";
  /** 1 = dragging right/down grows the value; -1 = dragging left/up grows it. */
  dir?: 1 | -1;
  get: () => number;
  set: (value: number) => void;
  fallback: number;
  min: number | (() => number);
  max: number | (() => number);
  /** If provided, double-click/Home/0 clears storage and calls this instead of set(fallback). */
  onReset?: () => void;
  onEnd?: (value: number | null) => void;
}

export function resizeHandle(node: HTMLElement, initial: ResizeHandleOptions) {
  let opts = initial;
  let dragging = false;
  let startPos = 0;
  let startVal = 0;
  let activePointerId: number | null = null;

  const resolveBound = (b: number | (() => number)) => (typeof b === "function" ? b() : b);
  const clamp = (v: number) => clampRange(v, resolveBound(opts.min), resolveBound(opts.max));

  const onPointerMove = (e: PointerEvent) => {
    if (!dragging) return;
    const curPos = opts.axis === "x" ? e.clientX : e.clientY;
    const delta = (curPos - startPos) * (opts.dir ?? 1);
    opts.set(clamp(startVal + delta));
  };

  const cleanupDrag = (pointerId?: number) => {
    if (!dragging) return;
    dragging = false;
    window.removeEventListener("pointermove", onPointerMove);
    window.removeEventListener("pointerup", finishDrag);
    window.removeEventListener("pointercancel", finishDrag);
    const pid = pointerId ?? activePointerId;
    activePointerId = null;
    if (pid !== null) {
      try {
        if (node.hasPointerCapture(pid)) node.releasePointerCapture(pid);
      } catch {
        // Ignore if capture was already lost.
      }
    }
    node.classList.remove("dragging");
    delete document.body.dataset.resizing;
  };

  const finishDrag = (e?: PointerEvent) => {
    if (!dragging) return;
    cleanupDrag(e?.pointerId);
    const v = clamp(opts.get());
    opts.set(v);
    saveSize(opts.key, v);
    opts.onEnd?.(v);
  };

  const onPointerDown = (e: PointerEvent) => {
    if (e.button !== 0) return;
    e.preventDefault();
    dragging = true;
    activePointerId = e.pointerId;
    startPos = opts.axis === "x" ? e.clientX : e.clientY;
    startVal = opts.get();
    try {
      node.setPointerCapture(e.pointerId);
    } catch {
      // Fall back to window listeners if pointer capture is unavailable.
    }
    node.classList.add("dragging");
    document.body.dataset.resizing = opts.axis;
    window.addEventListener("pointermove", onPointerMove);
    window.addEventListener("pointerup", finishDrag);
    window.addEventListener("pointercancel", finishDrag);
  };

  const reset = () => {
    clearSize(opts.key);
    if (opts.onReset) {
      opts.onReset();
      opts.onEnd?.(null);
    } else {
      const next = clamp(opts.fallback);
      opts.set(next);
      opts.onEnd?.(next);
    }
  };

  const onDblClick = (e: MouseEvent) => {
    e.preventDefault();
    reset();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Home" || e.key === "0") {
      e.preventDefault();
      reset();
      return;
    }
    const step = e.shiftKey ? 48 : 16;
    const dir = opts.dir ?? 1;
    let delta = 0;
    if (opts.axis === "x") {
      if (e.key === "ArrowRight") delta = step * dir;
      else if (e.key === "ArrowLeft") delta = -step * dir;
    } else {
      if (e.key === "ArrowDown") delta = step * dir;
      else if (e.key === "ArrowUp") delta = -step * dir;
    }
    if (!delta) return;
    e.preventDefault();
    const next = clamp(opts.get() + delta);
    opts.set(next);
    saveSize(opts.key, next);
    opts.onEnd?.(next);
  };

  const prevTabIndex = node.getAttribute("tabindex");
  if (prevTabIndex === null) node.tabIndex = 0;

  node.addEventListener("pointerdown", onPointerDown);
  node.addEventListener("dblclick", onDblClick);
  node.addEventListener("keydown", onKeyDown);

  return {
    update(next: ResizeHandleOptions) {
      opts = next;
    },
    destroy() {
      cleanupDrag();
      node.removeEventListener("pointerdown", onPointerDown);
      node.removeEventListener("dblclick", onDblClick);
      node.removeEventListener("keydown", onKeyDown);
      if (prevTabIndex === null) node.removeAttribute("tabindex");
    },
  };
}
