<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    title,
    subtitle = "",
    width = "480px",
    onclose,
    headerExtra,
    children,
    footer,
  }: {
    title: string;
    subtitle?: string;
    width?: string;
    onclose: () => void;
    headerExtra?: Snippet;
    children: Snippet;
    footer?: Snippet;
  } = $props();

  function onkeydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      onclose();
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="drawer-back" role="presentation" onclick={onclose}>
  <div
    class="drawer"
    style:--w={width}
    role="dialog"
    aria-modal="true"
    aria-label={title}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => { if (e.key === "Escape") { e.stopPropagation(); onclose(); } }}
  >
    <header class="drawer-head">
      <div class="grow minw0">
        <div class="row wrap">
          <h2 class="ellipsis">{title}</h2>
          {@render headerExtra?.()}
        </div>
        {#if subtitle}
          <div class="tiny muted ellipsis">{subtitle}</div>
        {/if}
      </div>
      <button class="outline small" onclick={onclose} aria-label="Close drawer">✕ Close</button>
    </header>

    <div class="drawer-body scroll">
      {@render children()}
    </div>

    {#if footer}
      <footer class="drawer-foot">
        {@render footer()}
      </footer>
    {/if}
  </div>
</div>

<style>
  .drawer-back {
    position: fixed;
    inset: 0;
    z-index: 45;
    background: rgba(0, 0, 0, 0.36);
    backdrop-filter: blur(2px);
    display: flex;
    justify-content: flex-end;
    animation: drawerFade 160ms ease;
  }
  .drawer {
    width: min(var(--w), 94vw);
    height: 100%;
    background: var(--panel);
    border-left: 1px solid var(--line-strong);
    box-shadow: var(--shadow);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    animation: drawerSlideIn 210ms var(--ease);
  }
  .drawer-head {
    display: flex;
    align-items: center;
    gap: 0.7em;
    padding: 0.85em 1.25em;
    border-bottom: 1px solid var(--line);
    background: var(--bg2);
    flex: none;
  }
  .drawer-head h2 {
    margin: 0;
    font-size: 1.08em;
  }
  .minw0 { min-width: 0; }
  .drawer-body {
    flex: 1;
    min-height: 0;
    padding: 1.1em 1.25em;
    display: flex;
    flex-direction: column;
    gap: 0.9em;
  }
  .drawer-foot {
    display: flex;
    align-items: center;
    gap: 0.5em;
    justify-content: flex-end;
    padding: 0.75em 1.25em;
    border-top: 1px solid var(--line);
    background: var(--bg2);
    flex: none;
  }
  @keyframes drawerFade {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  @keyframes drawerSlideIn {
    from { transform: translateX(28px); opacity: 0; }
    to { transform: none; opacity: 1; }
  }
</style>
