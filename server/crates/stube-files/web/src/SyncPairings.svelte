<script module lang="ts">
  import type { ModuleContext } from "@stube/sdk";

  // Per window, so a retry after closing the details sends the same key.
  const attempts = new WeakMap<
    ModuleContext,
    Record<string, string | undefined>
  >();

  const PRESETS: Readonly<Record<string, string>> = {
    home: "Home",
    work: "Work",
    travel: "Travel",
    shared: "Shared",
    other: "Other",
  };
  const STALE_AFTER = 120_000;

  function ago(age: number): string {
    const minutes = Math.floor(age / 60_000);
    if (minutes < 1) return "less than a minute ago";
    const [count, unit] =
      minutes < 60
        ? [minutes, "minute"]
        : minutes < 1440
          ? [Math.floor(minutes / 60), "hour"]
          : [Math.floor(minutes / 1440), "day"];
    return `${String(count)} ${unit}${count === 1 ? "" : "s"} ago`;
  }

  // The Mac shows the same code. It comes from the random end of the ID.
  const codeOf = (id: string): string => id.slice(-6).toUpperCase();
</script>

<script lang="ts">
  import { ProblemError } from "@stube/sdk";
  import { Button, Dialog } from "@stube/ui";
  import { onDestroy, tick, untrack } from "svelte";
  import {
    newKey,
    stopSyncPairing,
    syncPairings,
    type SyncPairing,
  } from "./api.ts";

  let {
    ctx,
    id,
    label,
  }: {
    ctx: ModuleContext;
    id: string;
    /** The folder's name, for the confirmation. */
    label: string;
  } = $props();

  const uid = $props.id();
  const controller = new AbortController();
  let reading: AbortController | undefined;
  let rows = $state.raw<readonly SyncPairing[] | null>(null);
  let loading = $state(false);
  let failed = $state(false);
  // Said aloud only when the rows already show it; a failure is also written out.
  interface Outcome {
    text: string;
    hidden: boolean;
  }
  let outcome = $state<Outcome | null>(null);
  let sending = $state(false);
  let asked = $state.raw<{ mac: SyncPairing; name: string } | null>(null);
  let readAt = { steady: 0, wall: 0 };
  let elapsed = $state(0);
  let announcement = $state<HTMLElement>();
  let list = $state<HTMLElement>();

  function clear(): void {
    rows = null;
    asked = null;
    loading = false;
    failed = false;
  }

  // Sign-out and a household switch end the window's signal.
  const ended = (): void => {
    clear();
    outcome = null;
  };
  // The module context, and so its signal, is the same for this component's life.
  const session = untrack(() => ctx.signal);
  session.addEventListener("abort", ended, { once: true });
  onDestroy(() => {
    session.removeEventListener("abort", ended);
    controller.abort();
  });

  $effect(() => {
    if (!rows?.length) return;
    const tickOver = setInterval(() => {
      // The steady clock can stand still while a device sleeps.
      elapsed = Math.max(
        performance.now() - readAt.steady,
        Date.now() - readAt.wall,
      );
    }, 1000);
    return () => {
      clearInterval(tickOver);
    };
  });

  /** Reads the Macs afresh. Rows of an earlier answer are not kept on screen. */
  export async function load(): Promise<void> {
    outcome = null;
    await read();
  }

  async function read(): Promise<void> {
    reading?.abort();
    reading = new AbortController();
    const signal = AbortSignal.any([
      ctx.signal,
      controller.signal,
      reading.signal,
    ]);
    // A call, because a later read, sign-out or closing can end it between awaits.
    const dropped = (): boolean => signal.aborted;
    clear();
    if (dropped()) return;
    loading = true;
    try {
      const next = await syncPairings(ctx.api, id, signal);
      if (dropped()) return;
      readAt = { steady: performance.now(), wall: Date.now() };
      elapsed = 0;
      rows = next;
    } catch {
      if (!dropped()) failed = true;
    }
    if (!dropped()) loading = false;
  }

  function nameOf(mac: SyncPairing): string {
    const code = codeOf(mac.pairing_id);
    const clash =
      (rows ?? []).filter((other) => codeOf(other.pairing_id) === code).length >
      1;
    return `${PRESETS[mac.label] ?? "Other"} Mac · ${clash ? mac.pairing_id : code}`;
  }

  function contact(mac: SyncPairing): string {
    const age = mac.age + elapsed;
    const quiet = mac.stale || age >= STALE_AFTER ? "No recent contact. " : "";
    return `${quiet}Last contact ${ago(age)}.`;
  }

  async function stop(mac: SyncPairing, name: string): Promise<void> {
    asked = null;
    outcome = { text: `Asking ${name} to stop…`, hidden: false };
    sending = true;
    const keys = attempts.get(ctx) ?? {};
    attempts.set(ctx, keys);
    const attempt = `${id}/${mac.pairing_id}`;
    const key = keys[attempt] ?? newKey();
    keys[attempt] = key;
    let said: Outcome;
    try {
      const state = await stopSyncPairing(
        ctx.api,
        id,
        mac.pairing_id,
        key,
        ctx.signal,
      );
      keys[attempt] = undefined;
      said = {
        text:
          state === "stopped"
            ? `${name} had already stopped.`
            : `Stop requested for ${name}.`,
        hidden: true,
      };
    } catch (error) {
      const status = error instanceof ProblemError ? error.status : 0;
      // The server replays a definitive refusal under its key for a day.
      const refused = status >= 400 && status < 500 && status !== 409;
      if (refused) keys[attempt] = undefined;
      said = {
        text: refused
          ? // An earlier try, or a resend after a lost reply, may have arrived.
            `The server refused the request to stop ${name}. Check its state before you try again.`
          : `Could not confirm the stop for ${name}. Check its state before you try again.`,
        hidden: false,
      };
    }
    sending = false;
    const gone = (): boolean => ctx.signal.aborted || controller.signal.aborted;
    if (gone()) return;
    outcome = said;
    await read();
    await tick();
    // The button that opened the confirmation is gone with the old rows.
    if (gone() || !announcement) return;
    const root = announcement.getRootNode() as Document | ShadowRoot;
    // Outside a shadow root, its activeElement is null: ask the page too.
    const focused = root.activeElement ?? document.activeElement;
    const host = root instanceof ShadowRoot ? root.host : null;
    if (focused && focused !== document.body && focused !== host) return;
    const row = list?.querySelector<HTMLElement>(
      `[data-pairing="${mac.pairing_id}"]`,
    );
    (row ?? announcement).focus();
  }
</script>

<p role="status">
  {#if loading}Checking Macs…{:else if failed}Mac list unavailable.{:else if rows?.length === 0}No
    Mac has reported for this folder.{/if}
</p>
<p
  role="status"
  tabindex="-1"
  class:hidden={outcome?.hidden && rows !== null}
  bind:this={announcement}
>
  {outcome?.text}
</p>
{#if rows?.length}
  <h3 id="{uid}-macs">Macs for this folder</h3>
  <ul aria-labelledby="{uid}-macs" bind:this={list}>
    {#each rows as mac (mac.pairing_id)}
      {@const name = nameOf(mac)}
      <li tabindex="-1" data-pairing={mac.pairing_id}>
        <p class="name">{name}</p>
        {#if mac.state === "stop_requested"}
          <p>
            Stop requested, not yet confirmed. This Mac may keep syncing until
            it checks in. Its copies stay.
          </p>
        {:else if mac.state === "stopped"}
          <p>Stopped. This Mac reported the disconnect and keeps its copies.</p>
        {/if}
        <p class="contact">{contact(mac)}</p>
        {#if mac.state === "reported"}
          <Button
            size="sm"
            aria-label="Stop syncing {name}"
            disabled={sending}
            onclick={() => {
              asked = { mac, name };
            }}
          >
            Stop syncing…
          </Button>
        {/if}
      </li>
    {/each}
  </ul>
{/if}
<Dialog
  open={asked !== null}
  title="Stop folder sync on {asked?.name ?? ''}?"
  description="Only this Mac is asked to stop syncing “{label}”. It may keep syncing until it receives the request: a closed or offline Mac stops at its next check. It keeps its copies."
  onclose={() => {
    asked = null;
  }}
>
  <p>
    This does not sign the Mac out. To do that, use Sessions and devices in
    Settings.
  </p>
  {#snippet actions()}
    <Button
      onclick={() => {
        asked = null;
      }}
    >
      Cancel
    </Button>
    <Button
      variant="danger"
      onclick={() => {
        if (asked) void stop(asked.mac, asked.name);
      }}
    >
      Stop syncing
    </Button>
  {/snippet}
</Dialog>

<style>
  h3 {
    margin: 0 0 var(--space-2);
    font: var(--type-label);
    color: var(--ink-muted);
  }

  ul {
    display: grid;
    gap: var(--space-3);
    margin: 0 0 var(--space-3);
    padding: 0;
    list-style: none;
  }

  li {
    display: grid;
    justify-items: start;
    gap: var(--space-1);
    padding-block-start: var(--space-3);
    border-block-start: 1px solid var(--line);
  }

  p {
    margin: 0;
    overflow-wrap: anywhere;
  }

  p[role="status"]:not(:empty) {
    margin-block-end: var(--space-3);
  }

  li:focus-visible,
  p:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .hidden {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  .name {
    font: var(--type-label);
  }

  .contact {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
