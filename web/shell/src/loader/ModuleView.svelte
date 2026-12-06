<script lang="ts">
  import type { ModuleContext, MountHandle } from "@stube/sdk";
  import { Button, EmptyState } from "@stube/ui";
  import { onMount } from "svelte";
  import type { ManifestModule } from "../boot/types.ts";
  import { errorMessage } from "../context/http.ts";
  import { LoadError, type ModuleLoader, unmountWithin } from "./loader.ts";

  let {
    module,
    loader,
    context,
    onclose,
    unmountTimeoutMs = 5_000,
  }: {
    module: ManifestModule;
    loader: ModuleLoader;
    /** The window's context for one mount; `signal` aborts when that mount ends. */
    context: (signal: AbortSignal) => ModuleContext;
    onclose: () => void;
    unmountTimeoutMs?: number;
  } = $props();

  let host: HTMLDivElement;
  let failure: { message: string; retryable: boolean } | null = $state(null);
  let current: { handle: MountHandle | null; abort: AbortController } | null =
    null;

  async function start(): Promise<void> {
    failure = null;
    const abort = new AbortController();
    const mounting = { handle: null as MountHandle | null, abort };
    current = mounting;
    let handle: MountHandle;
    try {
      handle = await loader.mount(host, module, context(abort.signal));
    } catch (error) {
      console.error(error);
      abort.abort();
      if (current === mounting)
        failure = {
          message: errorMessage(error),
          retryable: !(error instanceof LoadError) || error.retryable,
        };
      return;
    }
    if (current === mounting) mounting.handle = handle;
    // Closed or retried while mounting: end this mount now.
    else {
      await unmountWithin(handle, unmountTimeoutMs);
      abort.abort();
    }
  }

  /** Ends the mount: `unmount`, then aborts its signal. False when `unmount` failed or hung. */
  export async function teardown(): Promise<boolean> {
    const mounted = current;
    current = null;
    if (!mounted) return true;
    const ok = mounted.handle
      ? await unmountWithin(mounted.handle, unmountTimeoutMs)
      : true;
    mounted.abort.abort();
    if (!ok)
      failure = {
        message: `${module.id} did not stop within ${String(unmountTimeoutMs / 1000)} s`,
        retryable: true,
      };
    return ok;
  }

  async function retry(): Promise<void> {
    await teardown();
    await start();
  }

  onMount(() => {
    void start();
    return () => void teardown();
  });
</script>

<div class="host" bind:this={host} hidden={failure !== null}></div>
{#if failure !== null}
  <div class="failed">
    <EmptyState
      icon="error"
      tone="danger"
      title={failure.retryable
        ? "This app stopped working"
        : "This app can't run in this version of Stube"}
      description={failure.message}
    >
      {#snippet actions()}
        {#if failure?.retryable}
          <Button variant="primary" onclick={retry}>Try again</Button>
        {/if}
        <Button onclick={onclose}>Close window</Button>
      {/snippet}
    </EmptyState>
  </div>
{/if}

<style>
  .host,
  .failed {
    block-size: 100%;
    overflow: auto;
  }

  .failed {
    display: grid;
    place-items: center;
  }
</style>
