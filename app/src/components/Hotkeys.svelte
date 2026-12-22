<script lang="ts">
  import { app } from "../lib/state.svelte";
  import { ACTIONS, keyOf } from "../lib/keys";
</script>

<div class="modal-back" role="presentation" onclick={() => (app.helpKeys = false)}>
  <div class="modal" role="dialog" aria-label="Hotkeys" tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (app.helpKeys = false)}>
    <header><h2 class="grow">Hotkeys</h2><button class="ghost" onclick={() => (app.helpKeys = false)}>✕</button></header>
    <div class="body">
      <table>
        <tbody>
          {#each ACTIONS as a}
            <tr><td><kbd>{keyOf(a.id)}</kbd></td><td>{a.label}</td></tr>
          {/each}
          <tr><td><kbd>Ctrl+Enter</kbd></td><td>Send (in the task, message and chat boxes)</td></tr>
          <tr><td><kbd>Esc</kbd></td><td>Close a dialog</td></tr>
        </tbody>
      </table>
      <p class="muted small">Change them in Settings → Hotkeys.</p>
    </div>
  </div>
</div>

<style>
  td { padding: 0.25em 1em 0.25em 0; }
</style>
