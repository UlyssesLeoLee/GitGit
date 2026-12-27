<!--
  Top status bar — embeds an always-visible indicator for the
  embedded server's runtime state. Components elsewhere can read
  the same store via `$server`.
-->
<script lang="ts">
  import { server, serverBusy, startServer, stopServer } from '$lib/stores/server';
  import { t } from '$lib/i18n';
  import { formatUptime } from '$lib/utils/format';
  import { catalog } from '$lib/i18n';
  import { pushToast } from '$lib/stores/toasts';
  import { friendlyError } from '$lib/utils/errors';

  async function attempt(action: () => Promise<void>): Promise<void> {
    try {
      await action();
    } catch (e) {
      pushToast('error', friendlyError(e));
    }
  }
</script>

<header
  class="flex h-12 items-center justify-between border-b-2 border-ink bg-slate-50 px-4 dark:bg-slate-800"
  data-testid="server-status-bar"
>
  <div class="flex items-center gap-3 text-sm">
    <span
      class="inline-block h-2.5 w-2.5 rounded-full border border-ink"
      class:bg-accent-500={$server.running}
      class:bg-slate-400={!$server.running}
      data-testid="server-indicator"
    ></span>
    <!-- `[FACT]` The running/stopped state is a comic caption: a yellow
         box with a hard ink outline, the way a comic shouts the state
         of the panel. -->
    <span class="caption" data-testid="server-state-caption">
      {#if $server.running}{$catalog['dashboard.running']}{:else}{$catalog['dashboard.stopped']}{/if}
    </span>
    {#if $server.running}
      <span class="text-slate-500 dark:text-slate-400">
        · {$catalog['dashboard.port']} {$server.bind} · {$catalog['dashboard.uptime']} {formatUptime($server.uptime_secs)}
      </span>
    {/if}
  </div>

  <div class="flex items-center gap-2">
    {#if $server.running}
      <button
        type="button"
        class="btn-secondary"
        disabled={$serverBusy}
        onclick={() => attempt(stopServer)}
        data-testid="stop-server"
      >
        {$catalog['dashboard.stop']}
      </button>
    {:else}
      <button
        type="button"
        class="btn-primary"
        disabled={$serverBusy}
        onclick={() => attempt(() => startServer())}
        data-testid="start-server"
      >
        {$catalog['dashboard.start']}
      </button>
    {/if}
  </div>
</header>
