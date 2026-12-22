<script lang="ts">
  import { STATUS_META, type BoardStatus } from "../lib/boardStatus";

  let {
    status,
    size = 15,
    title = "",
    animated = true,
  }: {
    status: BoardStatus;
    size?: number;
    title?: string;
    animated?: boolean;
  } = $props();

  const meta = $derived(STATUS_META[status] ?? STATUS_META.idle);
</script>

<span
  class="status-icon {status}"
  class:animated
  style:--icon-color={meta.color}
  title={title || `${meta.label}: ${meta.description}`}
  aria-label={meta.label}
>
  <svg
    viewBox="0 0 16 16"
    width={size}
    height={size}
    fill="none"
    aria-hidden="true"
  >
    {#if status === "needs_you"}
      <!-- Triangle with exclamation mark -->
      <path
        d="M7.14 2.15a1 1 0 0 1 1.72 0l5.64 9.76A1 1 0 0 1 13.64 13.4H2.36a1 1 0 0 1-.86-1.49L7.14 2.15Z"
        fill="color-mix(in srgb, var(--icon-color) 24%, transparent)"
        stroke="var(--icon-color)"
        stroke-width="1.5"
        stroke-linejoin="round"
      />
      <path d="M8 5.6v3.5" stroke="var(--icon-color)" stroke-width="1.7" stroke-linecap="round" />
      <circle cx="8" cy="11.35" r="0.95" fill="var(--icon-color)" />
    {:else if status === "blocked"}
      <!-- Stop octagon with X -->
      <path
        d="M5.4 1.8h5.2l3.6 3.6v5.2l-3.6 3.6H5.4l-3.6-3.6V5.4l3.6-3.6Z"
        fill="color-mix(in srgb, var(--icon-color) 22%, transparent)"
        stroke="var(--icon-color)"
        stroke-width="1.5"
        stroke-linejoin="round"
      />
      <path d="M5.7 5.7l4.6 4.6M10.3 5.7l-4.6 4.6" stroke="var(--icon-color)" stroke-width="1.6" stroke-linecap="round" />
    {:else if status === "working"}
      <!-- Active dot inside rotating arc -->
      <circle cx="8" cy="8" r="5.6" stroke="color-mix(in srgb, var(--icon-color) 30%, transparent)" stroke-width="1.6" />
      <path
        class="arc"
        d="M8 2.4A5.6 5.6 0 0 1 13.6 8"
        stroke="var(--icon-color)"
        stroke-width="1.8"
        stroke-linecap="round"
      />
      <circle cx="8" cy="8" r="2.4" fill="var(--icon-color)" />
    {:else if status === "done"}
      <!-- Circle with checkmark -->
      <circle
        cx="8"
        cy="8"
        r="6"
        fill="color-mix(in srgb, var(--icon-color) 20%, transparent)"
        stroke="var(--icon-color)"
        stroke-width="1.5"
      />
      <path d="M5.2 8.2l1.9 1.9 3.8-4.1" stroke="var(--icon-color)" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" />
    {:else}
      <!-- Idle hollow dashed circle -->
      <circle
        cx="8"
        cy="8"
        r="5.3"
        stroke="var(--icon-color)"
        stroke-width="1.4"
        stroke-dasharray="2.4 2.2"
      />
    {/if}
  </svg>
</span>

<style>
  .status-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    line-height: 0;
  }
  .status-icon.working.animated .arc {
    transform-origin: 8px 8px;
    animation: boardSpin 2.4s linear infinite;
  }
  @keyframes boardSpin {
    from { transform: rotate(0deg); }
    to { transform: rotate(360deg); }
  }
  @media (prefers-reduced-motion: reduce) {
    .status-icon.working.animated .arc {
      animation: none;
    }
  }
</style>
