<script lang="ts">
  import { openPath, openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
  import { api, type FilePreview } from "../lib/api";
  import { untrack } from "svelte";
  import { app, fail, openPreview, refreshBoards, rememberDocs, toast } from "../lib/state.svelte";
  import { bytes, markdown } from "../lib/util";

  let file: FilePreview | null = $state(null);
  let blobUrl = $state("");
  let note = $state("");
  let reloadTick = $state(0);

  $effect(() => {
    const p = app.preview;
    const b = app.previewBoard;
    void reloadTick;
    file = null;
    api.previewFile(p, b || undefined).then((f) => {
      file = f;
      if (f.kind !== "missing" && f.kind !== "too-big") untrack(() => rememberDocs([f.path]));
      if (blobUrl) URL.revokeObjectURL(blobUrl);
      blobUrl = "";
      if (f.kind === "pdf" || (f.kind === "html" && !f.url)) {
        const body = f.kind === "pdf" ? Uint8Array.from(atob(f.data), (c) => c.charCodeAt(0)) : f.text;
        blobUrl = URL.createObjectURL(new Blob([body], { type: f.mime }));
      }
    }).catch(fail);
    return () => { if (blobUrl) URL.revokeObjectURL(blobUrl); };
  });

  function close() { app.preview = ""; }

  function resolveRelativePath(baseFile: string, rel: string): string {
    const cleaned = rel.replace(/^<|>$/g, "").split(/[?#]/)[0];
    let decoded = cleaned;
    try { decoded = decodeURIComponent(cleaned); } catch {}
    if (/^file:\/\//i.test(decoded)) {
      let p = decoded.replace(/^file:\/\/(?:localhost)?\/?/i, "");
      if (!/^[A-Za-z]:[\\/]/.test(p) && !decoded.startsWith("file:///")) return p;
      return /^[A-Za-z]:/.test(p) ? p : `/${p}`;
    }
    if (/^[A-Za-z]:[\\/]/.test(decoded) || decoded.startsWith("/") || /^~[\\/]/.test(decoded)) {
      return decoded;
    }
    const sep = baseFile.includes("\\") ? "\\" : "/";
    const baseParts = baseFile.split(/[\\/]/);
    baseParts.pop();
    for (const seg of decoded.split(/[\\/]/)) {
      if (!seg || seg === ".") continue;
      if (seg === "..") {
        if (baseParts.length > 1) baseParts.pop();
      } else {
        baseParts.push(seg);
      }
    }
    return baseParts.join(sep);
  }

  function onMdClick(e: MouseEvent) {
    const a = (e.target as HTMLElement | null)?.closest("a");
    if (!a) return;
    const href = a.getAttribute("href") ?? "";
    if (!href) return;
    if (href.startsWith("#")) return;
    e.preventDefault();
    if (/^https?:\/\//i.test(href) || /^mailto:/i.test(href)) {
      openUrl(href).catch(() => openPath(href).catch(fail));
      return;
    }
    if (/^https?:\/\/preview\.localhost\/fs\//i.test(href) || /^preview:\/\/localhost\/fs\//i.test(href)) {
      const m = href.match(/\/fs\/([^?#]+)/);
      if (m) {
        let p = m[1];
        try { p = decodeURIComponent(p); } catch {}
        const fsPath = /^[A-Za-z]:/.test(p) ? p : `/${p}`;
        openPreview(fsPath, app.previewBoard, app.previewRef);
      }
      return;
    }
    const resolved = resolveRelativePath(file?.path || app.preview, href);
    if (resolved) openPreview(resolved, app.previewBoard, app.previewRef);
  }

  async function sendNote() {
    const t = note.trim();
    if (!t || !app.previewBoard) return;
    try {
      const name = app.preview.split(/[\\/]/).pop();
      if (app.previewRef) await api.post(app.previewBoard, "reply", app.previewRef, `review ${name}: ${t}`);
      else await api.post(app.previewBoard, "message", null, `review ${app.preview}: ${t}`);
      note = "";
      toast("Note posted to the board.", "ok");
      await refreshBoards();
    } catch (e) { fail(e); }
  }
</script>

<div class="modal-back" role="presentation" onclick={close}>
  <div class="modal pv" role="dialog" aria-label="File preview" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && close()}>
    <header>
      <div class="grow ellipsis"><b>{app.preview.split(/[\\/]/).pop()}</b> <span class="muted small">{app.preview}</span></div>
      <button class="small" onclick={() => reloadTick++} title="Reload file from disk">Reload</button>
      <button class="small" onclick={() => openPath(app.preview).catch(fail)}>Open in its app</button>
      <button class="small" onclick={() => revealItemInDir(app.preview).catch(fail)}>Show in folder</button>
      <button class="ghost" aria-label="Close" onclick={close}>✕</button>
    </header>
    <div class="content">
      {#if !file}<div class="empty">Loading…</div>
      {:else if file.kind === "missing"}<div class="empty">That file does not exist (yet): {file.path}</div>
      {:else if file.kind === "too-big"}<div class="empty">Too big to preview here ({bytes(file.size)}). Use “Open in its app”.</div>
      {:else if file.kind === "markdown"}<div class="md doc" role="presentation" onclick={onMdClick}>{@html markdown(file.text)}</div>
      {:else if file.kind === "html" && (file.url || blobUrl)}<iframe title="preview" src={file.url || blobUrl} sandbox="allow-scripts allow-same-origin allow-forms allow-popups"></iframe>
      {:else if file.kind === "pdf" && blobUrl}<iframe title="preview" src={blobUrl}></iframe>
      {:else if file.kind === "image"}<div class="img"><img alt="preview" src="data:{file.mime};base64,{file.data}" /></div>
      {:else}<pre class="mono doc">{file.text}</pre>{/if}
    </div>
    {#if app.previewBoard}
      <footer>
        <input class="grow" bind:value={note} placeholder="Review note for the agent (posted as a reply on {app.previewBoard})" onkeydown={(e) => e.key === "Enter" && sendNote()} />
        <button class="primary" disabled={!note.trim()} onclick={sendNote}>Send note</button>
      </footer>
    {/if}
  </div>
</div>

<style>
  .pv { width: 94vw; height: 90vh; }
  .content { flex: 1; min-height: 0; overflow: auto; background: var(--bg); }
  .doc { max-width: 900px; margin: 0 auto; padding: 1.2em 1.5em; }
  iframe { width: 100%; height: 100%; border: 0; background: white; }
  .img { display: flex; justify-content: center; padding: 1em; }
  .img img { max-width: 100%; }
</style>
