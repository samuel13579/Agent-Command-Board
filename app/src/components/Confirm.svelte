<script lang="ts">
  import { app } from "../lib/state.svelte";
  let noBtn: HTMLButtonElement | undefined = $state();
  $effect(() => { if (app.confirm) noBtn?.focus(); });
</script>

{#if app.confirm}
  {@const c = app.confirm}
  <div class="modal-back" role="presentation" onclick={() => c.done(false)}>
    <div class="modal" style="width: 520px" role="alertdialog" aria-label="Confirm" tabindex="-1" onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => { if (e.key === "Escape") c.done(false); }}>
      <div class="body"><p class="text">{c.text}</p></div>
      <footer>
        <button class:danger={c.danger} onclick={() => c.done(true)}>{c.yes}</button>
        <button class="primary" bind:this={noBtn} onclick={() => c.done(false)}>{c.no}</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .text { white-space: pre-wrap; margin: 0; }
</style>
