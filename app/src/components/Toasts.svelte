<script lang="ts">
  import { app, dismiss } from "../lib/state.svelte";
</script>

<div class="toasts" aria-live="polite">
  {#each app.toasts as t (t.id)}
    <div class="toast {t.kind}" role="status">
      <div class="grow">{t.text}</div>
      {#if t.action}<button class="outline small" onclick={() => { t.action?.run(); dismiss(t.id); }}>{t.action.label}</button>{/if}
      <button class="outline small" aria-label="Close" onclick={() => dismiss(t.id)}>✕</button>
    </div>
  {/each}
</div>

<style>
  .toasts { position: fixed; right: 16px; bottom: 50px; display: flex; flex-direction: column; gap: 8px; z-index: 80; max-width: 460px; }
  .toast {
    display: flex;
    gap: 0.6em;
    align-items: flex-start;
    background: var(--panel);
    border: 1px solid var(--line-strong);
    border-left: 4px solid var(--accent);
    border-radius: var(--radius-sm);
    padding: 0.65em 0.75em;
    box-shadow: var(--shadow);
    white-space: pre-wrap;
    word-break: break-word;
    animation: toastIn 190ms var(--ease);
  }
  .toast.ok { border-left-color: var(--c-green); }
  .toast.warn { border-left-color: var(--c-yellow); }
  .toast.error { border-left-color: var(--c-red); }
  @keyframes toastIn {
    from { transform: translateX(20px); opacity: 0; }
    to { transform: none; opacity: 1; }
  }
</style>
