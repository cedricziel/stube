<script lang="ts">
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import {
    Button,
    Dialog,
    EmptyState,
    Icon,
    ProblemView,
    Spinner,
    Switch,
  } from "@stube/ui";
  import { untrack } from "svelte";
  import AttachMount from "./AttachMount.svelte";
  import {
    type AvailableMount,
    type FileNode,
    type Mount,
    type ScanRequest,
    type Space,
    detachMount,
    getNode,
    getPath,
    listAvailableMounts,
    listMounts,
    scanMount,
    setMountReading,
    toProblem,
  } from "./api.ts";
  import { pathLabels, withOwner } from "./shared-space.ts";
  import type { Formats } from "./format.ts";
  import {
    adviceOf,
    leftOut,
    nameOf,
    offerName,
    refusalOf,
    stateOf,
  } from "./mounts.ts";
  import { dialogTexts } from "./texts/dialogs.ts";
  import { frameTexts } from "./texts/frame.ts";
  import { mountsTexts } from "./texts/mounts.ts";

  let {
    ctx,
    formats,
    spaces,
    labelOf,
    showHidden,
    onopen,
  }: {
    ctx: ModuleContext;
    formats: Formats;
    spaces: readonly Space[];
    labelOf: (node: FileNode) => string;
    showHidden: boolean;
    /** Opens a folder by its global id. */
    onopen: (folder: string) => void;
  } = $props();

  /** How often the page looks while something is under way. */
  const LOOK_AGAIN_MS = 3000;
  /** How long a scan asked for may wait in the queue before the page stops waiting for it. */
  const QUEUE_MS = 60_000;

  const t = mountsTexts();
  const { cancel } = dialogTexts();
  const { loading, unread } = frameTexts();
  /** The server's words, or null when it gave no answer. */
  const whyOf = (error: unknown): string | null =>
    error instanceof ProblemError ? error.title : null;
  const locale = untrack(() => ctx.session.locale);
  let mounts = $state.raw<readonly Mount[] | null>(null);
  let available = $state.raw<readonly AvailableMount[]>([]);
  let problem = $state.raw<ProblemError | null>(null);
  /** The name and the ancestors of each mount folder; missing for one the person cannot open. */
  let found = $state.raw<
    Readonly<
      Record<
        string,
        { readonly name: string; readonly above: readonly FileNode[] }
      >
    >
  >({});
  /** Scans asked for that have not started yet: when, and the last scan before them. */
  let waiting = $state.raw<
    Readonly<
      Record<string, { readonly at: number; readonly before: string | null }>
    >
  >({});
  let busy = $state<string | null>(null);
  let attaching = $state.raw<AvailableMount | null>(null);
  /** The question on screen, about one mount. */
  let asking = $state.raw<{
    readonly kind: "detach" | "empty";
    readonly mount: Mount;
  } | null>(null);
  let answering = $state(false);
  /** The switch that is being saved, and what it was set to. */
  let switching = $state.raw<{
    readonly id: string;
    readonly on: boolean;
  } | null>(null);

  const nameFor = (mount: Mount): string =>
    found[mount.folder]?.name ?? nameOf(mount.config_id);
  const isWaiting = (mount: Mount): boolean => mount.id in waiting;
  const offered = $derived(available.filter((each) => !each.attached));

  async function locate(all: readonly Mount[]): Promise<void> {
    const unknown = all.filter((mount) => !(mount.folder in found));
    if (unknown.length === 0) return;
    const located = await Promise.all(
      unknown.map(async ({ folder }) => {
        const shown = await Promise.all([
          getNode(ctx.api, folder, ctx.signal),
          getPath(ctx.api, folder, ctx.signal),
        ]).catch(() => null);
        if (!shown) return [];
        const above = await withOwner(ctx.api, shown[1], spaces);
        return [[folder, { name: shown[0].name, above }] as const];
      }),
    );
    found = { ...found, ...Object.fromEntries(located.flat()) };
  }

  async function read(): Promise<void> {
    try {
      const [all, offers] = await Promise.all([
        listMounts(ctx.api, ctx.signal),
        listAvailableMounts(ctx.api, ctx.signal),
      ]);
      await locate(all);
      const before = mounts;
      mounts = all;
      available = offers;
      problem = null;
      const now = Date.now();
      waiting = Object.fromEntries(
        Object.entries(waiting).filter(([id, asked]) => {
          const mount = all.find((each) => each.id === id);
          return (
            mount?.state === "ready" &&
            mount.last_scan_at === asked.before &&
            now - asked.at < QUEUE_MS
          );
        }),
      );
      for (const mount of all) {
        const was = before?.find((each) => each.id === mount.id)?.state;
        if (
          was === "scanning" &&
          mount.state === "ready" &&
          mount.problem === null
        )
          ctx.toast(t.upToDate(nameFor(mount)), { kind: "success" });
      }
    } catch (error) {
      if (ctx.signal.aborted) return;
      // What is on screen stays; the next look may work again.
      if (mounts === null) problem = toProblem(error, unread);
      else console.error(error);
    }
  }
  untrack(() => {
    void read();
  });

  const underWay = $derived(
    (mounts ?? []).some(
      (mount) =>
        mount.state === "scanning" ||
        mount.state === "detaching" ||
        isWaiting(mount),
    ),
  );
  $effect(() => {
    if (!underWay) return;
    let timer: ReturnType<typeof setTimeout>;
    const look = (): void => {
      timer = setTimeout(() => {
        void read().then(() => {
          if (!stopped) look();
        });
      }, LOOK_AGAIN_MS);
    };
    let stopped = false;
    look();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  });

  async function scan(mount: Mount, body: ScanRequest): Promise<void> {
    busy = mount.id;
    try {
      await scanMount(ctx.api, mount.id, body, ctx.signal);
      waiting = {
        ...waiting,
        [mount.id]: { at: Date.now(), before: mount.last_scan_at },
      };
    } catch (error) {
      if (!ctx.signal.aborted)
        ctx.toast(refusalOf(error, nameFor(mount), t), { kind: "error" });
    } finally {
      busy = null;
    }
    // A changed count, for one, needs the current one.
    await read();
  }

  async function setReading(mount: Mount, on: boolean): Promise<void> {
    switching = { id: mount.id, on };
    try {
      await setMountReading(ctx.api, mount.id, on, ctx.signal);
      await read();
    } catch (error) {
      if (!ctx.signal.aborted)
        ctx.toast(t.readingKept(nameFor(mount), whyOf(error)), {
          kind: "error",
        });
    } finally {
      switching = null;
    }
  }

  async function answer(): Promise<void> {
    if (!asking || answering) return;
    const { kind, mount } = asking;
    answering = true;
    try {
      if (kind === "empty") await scan(mount, { accept_new_root: true });
      else {
        await detachMount(ctx.api, mount.id, ctx.signal);
        await read();
      }
    } catch (error) {
      if (!ctx.signal.aborted)
        ctx.toast(t.detach.failed(nameFor(mount), whyOf(error)), {
          kind: "error",
        });
    } finally {
      answering = false;
      asking = null;
    }
  }
</script>

<div class="mounts">
  {#if problem}
    <ProblemView
      {problem}
      onretry={() => {
        void read();
      }}
    />
  {:else if mounts === null}
    <div class="center"><Spinner label={loading} /></div>
  {:else if mounts.length === 0 && offered.length === 0}
    <EmptyState icon="folder" title={t.none.title} description={t.none.about} />
  {:else}
    <p class="intro">
      {t.intro}
    </p>
    {#if mounts.length > 0}
      <ul aria-label={t.attached}>
        {#each mounts as mount (mount.id)}
          {const name = $derived(nameFor(mount))}
          {const place = $derived(found[mount.folder])}
          {const advice = $derived(
            isWaiting(mount) ? null : adviceOf(mount, locale, t.advice),
          )}
          {const skipped = $derived(
            leftOut(mount.last_scan, formats, locale, t),
          )}
          <li data-mount={mount.id}>
            <div class="head">
              <Icon name={advice ? "warning" : "folder"} />
              <div class="text">
                {#if place}
                  <button
                    type="button"
                    class="name"
                    onclick={() => {
                      onopen(mount.folder);
                    }}
                  >
                    {name}
                  </button>
                {:else}
                  <span class="name">{name}</span>
                {/if}
                <span class="meta">
                  {place
                    ? t.in(pathLabels(place.above, labelOf).join(" / "))
                    : t.inLocked}
                </span>
                <span class="meta" data-state>
                  {isWaiting(mount)
                    ? t.state.soon
                    : stateOf(
                        mount,
                        locale,
                        mount.last_scan_at
                          ? formats.date(mount.last_scan_at)
                          : null,
                        t.state,
                      )}
                </span>
                {#if skipped}<span class="meta">{skipped}</span>{/if}
              </div>
            </div>
            {#if advice}<p class="advice">{advice.text}</p>{/if}
            {#if mount.state !== "detaching"}
              <Switch
                label={t.reading}
                description={t.readingAbout}
                disabled={switching !== null}
                bind:checked={
                  () =>
                    switching?.id === mount.id
                      ? switching.on
                      : mount.background_reading,
                  (on) => {
                    void setReading(mount, on);
                  }
                }
              />
              <div class="actions">
                {#if advice?.action}
                  {const action = $derived(advice.action)}
                  <Button
                    size="sm"
                    loading={busy === mount.id}
                    aria-label={t.of(action.label, name)}
                    onclick={() => {
                      void scan(mount, action.body);
                    }}
                  >
                    {action.label}
                  </Button>
                {/if}
                {#if mount.state === "unavailable" && mount.problem === "empty"}
                  <Button
                    size="sm"
                    variant="quiet"
                    aria-label={t.of(t.empty.use, name)}
                    onclick={() => {
                      asking = { kind: "empty", mount };
                    }}
                  >
                    {t.empty.open}
                  </Button>
                {/if}
                {#if mount.state === "ready" && !isWaiting(mount)}
                  <Button
                    size="sm"
                    loading={busy === mount.id}
                    aria-label={t.of(t.scan, name)}
                    onclick={() => {
                      void scan(mount, {});
                    }}
                  >
                    {t.scan}
                  </Button>
                {/if}
                <Button
                  size="sm"
                  variant="quiet"
                  aria-label={t.of(t.detach.detach, name)}
                  onclick={() => {
                    asking = { kind: "detach", mount };
                  }}
                >
                  {t.detach.open}
                </Button>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    {#if offered.length > 0}
      <h2>{t.ready}</h2>
      <ul aria-label={t.ready}>
        {#each offered as offer (offer.config_id)}
          <li class="offer" data-offer={offer.config_id}>
            <Icon name="folder" />
            <span class="name">{offerName(offer)}</span>
            <Button
              size="sm"
              variant={offered.length === 1 && mounts.length === 0
                ? "primary"
                : "secondary"}
              aria-label={t.of(t.attach.attach, offerName(offer))}
              onclick={() => {
                attaching = offer;
              }}
            >
              {t.attach.open}
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
  {/if}
</div>

{#if attaching}
  <AttachMount
    {ctx}
    offer={attaching}
    {spaces}
    {labelOf}
    {showHidden}
    onattached={(name: string) => {
      ctx.toast(t.attach.done(name), { kind: "success" });
      void read();
    }}
    onclose={() => {
      attaching = null;
    }}
  />
{/if}

{#if asking}
  {const { kind, mount } = $derived(asking)}
  <Dialog
    open
    locked={answering}
    title={kind === "detach" ? t.detach.title(nameFor(mount)) : t.empty.title}
    onclose={() => {
      asking = null;
    }}
  >
    {#if kind === "detach"}
      <p>
        {t.detach.about}
      </p>
      <p><strong>{t.detach.stays}</strong></p>
      <p>{t.detach.lost}</p>
    {:else}
      <p>
        {t.empty.about}
      </p>
      <p>{t.empty.after(nameFor(mount))}</p>
    {/if}
    {#snippet actions()}
      <Button
        variant="quiet"
        disabled={answering}
        onclick={() => {
          asking = null;
        }}
      >
        {cancel}
      </Button>
      <Button
        variant="danger"
        loading={answering}
        onclick={() => {
          void answer();
        }}
      >
        {kind === "detach" ? t.detach.detach : t.empty.use}
      </Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .mounts {
    display: grid;
    align-content: start;
    gap: var(--space-4);
    box-sizing: border-box;
    block-size: 100%;
    padding: var(--space-4);
    overflow-y: auto;
  }
  .center {
    display: grid;
    place-items: center;
    padding: var(--space-8);
  }
  .intro,
  .advice {
    margin: 0;
  }
  .intro,
  .meta {
    color: var(--ink-muted);
  }
  .meta {
    font: var(--type-meta);
  }
  h2 {
    margin: 0;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  ul {
    display: grid;
    gap: var(--space-3);
    max-inline-size: 44rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
  }
  .head,
  .offer {
    display: flex;
    gap: var(--space-3);
  }
  .offer {
    align-items: center;
  }
  .offer .name {
    flex: 1;
  }
  .text {
    display: grid;
    justify-items: start;
    gap: var(--space-1);
    min-inline-size: 0;
  }
  .name {
    min-inline-size: 0;
    overflow-wrap: anywhere;
    font: var(--type-body);
    font-weight: bold;
  }
  button.name {
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: none;
    color: var(--accent);
    text-align: start;
    cursor: pointer;
  }
  button.name:hover {
    text-decoration: underline;
  }
  button.name:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
</style>
