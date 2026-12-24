<script lang="ts">
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import { untrack } from "svelte";
  import Button from "./Button.svelte";
  import IconButton from "./IconButton.svelte";
  import Select from "./Select.svelte";
  import Spinner from "./Spinner.svelte";
  import TextField from "./TextField.svelte";
  import {
    type Member,
    type Share,
    type ShareLink,
    allowed,
    createLink,
    listMembers,
    objectLinks,
    objectShares,
    share as grant,
    unshare,
  } from "./sharing.ts";

  let {
    ctx,
    object,
    formats,
  }: {
    ctx: ModuleContext;
    object: string;
    /** How the window writes a date. */
    formats: { date(iso: string): string };
  } = $props();

  const ROLES: Readonly<Record<string, string>> = {
    viewer: "Can view",
    editor: "Can edit",
  };
  const EXPIRY_OPTIONS = [
    { value: "1", label: "1 day" },
    { value: "7", label: "7 days" },
    { value: "30", label: "30 days" },
  ];
  const DAY = 86_400_000;

  interface Access {
    readonly canShare: boolean;
    readonly shares: readonly Share[];
    readonly links: readonly ShareLink[];
    /** Subject ids to display names, as far as the core resolves them. */
    readonly names: ReadonlyMap<string, string>;
  }
  const NONE: Access = {
    canShare: false,
    shares: [],
    links: [],
    names: new Map(),
  };
  let access = $state.raw<Access | "failed" | null>(null);
  /** The link just created; its URL is shown here once and never listed again. */
  let created = $state<{ id: string; url: string } | null>(null);
  let days = $state("7");
  /** Members other than the caller, to share with. */
  let members = $state.raw<readonly Member[] | "failed">([]);
  /** Members who don't have a share of their own yet. */
  const candidates = $derived.by(() => {
    if (members === "failed" || typeof access !== "object" || !access)
      return [];
    const have = new Set(access.shares.map((s) => s.subject));
    return members.filter((m) => !have.has(m.id));
  });
  let picked = $state<string | undefined>();
  const person = $derived(
    candidates.some((m) => m.id === picked) ? picked : candidates[0]?.id,
  );
  let role = $state("viewer");
  let sharing = $state(false);
  let busy = $state(false);
  /** Ids being removed, so a second click doesn't send a second delete. */
  let removing = $state<ReadonlySet<string>>(new Set());

  // The panel is made per object (App keys it); leaving it cancels its requests.
  const leave = new AbortController();
  const signal = AbortSignal.any([untrack(() => ctx.signal), leave.signal]);
  $effect(() => () => {
    leave.abort();
  });

  /** Display names of the shares' subjects; a name the core can't resolve stays unnamed. */
  async function names(shares: readonly Share[]): Promise<Map<string, string>> {
    const subjects = shares.flatMap((s) => (s.subject ? [s.subject] : []));
    if (subjects.length === 0) return new Map();
    try {
      const refs = await ctx.objects.resolve(subjects);
      return new Map(refs.map((ref) => [ref.id, ref.title ?? ref.id]));
    } catch (error) {
      console.error(error);
      return new Map();
    }
  }

  // Shares and links need `share`; without it the panel only says so.
  untrack(() => {
    void (async () => {
      const canShare = await allowed(ctx.api, "share", object, signal);
      if (!canShare) return NONE;
      // The member list only feeds the picker; without it, links still work.
      void listMembers(ctx.api, signal).then(
        (all) => {
          members = all.filter((m) => m.id !== ctx.session.accountId);
        },
        (error: unknown) => {
          if (signal.aborted) return;
          console.error(error);
          members = "failed";
        },
      );
      const [shares, links] = await Promise.all([
        objectShares(ctx.api, object, signal).then(visible),
        objectLinks(ctx.api, object, signal),
      ]);
      return { canShare, shares, links, names: await names(shares) };
    })().then(
      (next) => {
        access = next;
      },
      (error: unknown) => {
        if (signal.aborted) return;
        console.error(error);
        access = "failed";
      },
    );
  });

  /** Says why `action` failed, with the problem's title and, when it adds something, its detail. */
  function failed(error: unknown, action: string): void {
    if (signal.aborted) return;
    console.error(error);
    let reason = ".";
    if (error instanceof ProblemError) {
      // The UI guidance asks for both; a detail that repeats the title is said once.
      const detail = error.detail?.trim();
      reason =
        detail === undefined || detail === "" || detail === error.title
          ? `: ${error.title}`
          : `: ${error.title} — ${detail}`;
    }
    ctx.toast(`${action}${reason}`, { kind: "error" });
  }

  /** The latest reload of each list; an older answer that arrives later is dropped. */
  const latest = { shares: 0, "share-links": 0 };

  /** Lists again only what a change touched; a failure leaves the list as it was. */
  async function reload(kind: "shares" | "share-links"): Promise<void> {
    const mine = ++latest[kind];
    try {
      if (kind === "share-links") {
        const links = await objectLinks(ctx.api, object, signal);
        // Read `access` after the wait, so a change that finished meanwhile is kept.
        if (mine === latest[kind] && typeof access === "object" && access)
          access = { ...access, links };
        return;
      }
      const shares = visible(await objectShares(ctx.api, object, signal));
      const named = await names(shares);
      if (mine === latest[kind] && typeof access === "object" && access)
        access = { ...access, shares, names: named };
    } catch (error) {
      if (!signal.aborted) console.error(error);
    }
  }

  async function create(): Promise<void> {
    busy = true;
    try {
      const expires = new Date(Date.now() + Number(days) * DAY).toISOString();
      // Files' links are view-only (files-sharing "Share links are view-only").
      const link = await createLink(ctx.api, object, "viewer", expires, signal);
      created = { id: link.id, url: link.url };
    } catch (error) {
      failed(error, "The link could not be created");
      return;
    } finally {
      busy = false;
    }
    await reload("share-links");
  }

  async function shareWith(subject: string): Promise<void> {
    sharing = true;
    try {
      await grant(ctx.api, object, subject, role, signal);
      // Busy until the list knows: meanwhile the person still looks shareable.
      await reload("shares");
    } catch (error) {
      failed(error, "The item could not be shared");
    } finally {
      sharing = false;
    }
  }

  async function remove(
    kind: "shares" | "share-links",
    id: string,
  ): Promise<void> {
    if (removing.has(id)) return;
    removing = new Set([...removing, id]);
    try {
      await unshare(ctx.api, kind, id, signal);
      if (created?.id === id) created = null;
    } catch (error) {
      failed(error, "Access could not be removed");
      return;
    } finally {
      removing = new Set([...removing].filter((r) => r !== id));
    }
    await reload(kind);
  }

  /** Shares without link subjects: links are listed on their own. */
  const visible = (shares: readonly Share[]): Share[] =>
    shares.filter((s) => !s.subject?.startsWith("stube:core:link:"));

  /** Who a share names; a household share says which of its members. */
  function subjectOf(share: Share, names: ReadonlyMap<string, string>): string {
    const name = share.subject ? names.get(share.subject) : undefined;
    if (share.audience === "everyone")
      return `${name ?? "Household"}, everyone`;
    if (share.audience === "members") return `${name ?? "Household"}, members`;
    return name ?? "Someone";
  }

  async function copy(url: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(url);
      ctx.toast("Link copied.");
    } catch {
      ctx.toast(
        "The link could not be copied. Select it and copy it yourself.",
        {
          kind: "error",
        },
      );
    }
  }
</script>

<section class="sharing" aria-label="Sharing">
  <h3>Sharing</h3>
  {#if access === null}
    <Spinner label="Loading sharing" />
  {:else if access === "failed"}
    <p class="note" data-ready>Sharing could not be loaded.</p>
  {:else}
    <div data-ready>
      {#if !access.canShare}
        <p class="note">
          Only people who can share this item see who has access.
        </p>
      {:else}
        {#if access.shares.length > 0}
          <ul>
            {#each access.shares as share (share.id)}
              <li>
                <span class="who">
                  {subjectOf(share, access.names)}
                </span>
                <span class="meta">{ROLES[share.role] ?? share.role}</span>
                <IconButton
                  label="Remove access"
                  icon="close"
                  size="sm"
                  disabled={removing.has(share.id)}
                  onclick={() => void remove("shares", share.id)}
                />
              </li>
            {/each}
          </ul>
        {/if}
        {#if access.links.length > 0}
          <ul>
            {#each access.links as link (link.id)}
              <li>
                <span class="who">View link</span>
                <span class="meta">
                  {link.expires_at
                    ? `Expires ${formats.date(link.expires_at)}`
                    : "Never expires"}
                </span>
                <IconButton
                  label="Revoke link"
                  icon="close"
                  size="sm"
                  disabled={removing.has(link.id)}
                  onclick={() => void remove("share-links", link.id)}
                />
              </li>
            {/each}
          </ul>
        {/if}
        {#if created}
          {@const url = created.url}
          <div class="created">
            <TextField label="New link" value={url} readonly />
            <Button onclick={() => void copy(url)}>Copy link</Button>
            <p class="note">Copy it now: the link is shown only once.</p>
          </div>
        {/if}
        {#if members === "failed"}
          <p class="note">Household members could not be loaded.</p>
        {:else if candidates.length > 0}
          <div class="create">
            <Select
              label="Person"
              options={candidates.map((m) => ({
                value: m.id,
                label: m.display_name,
              }))}
              value={person}
              onchange={(id: string) => {
                picked = id;
              }}
            />
            <Select
              label="Access"
              options={Object.entries(ROLES).map(([value, label]) => ({
                value,
                label,
              }))}
              bind:value={role}
            />
            <Button
              loading={sharing}
              disabled={person === undefined}
              onclick={() => {
                if (person) void shareWith(person);
              }}
            >
              Share
            </Button>
          </div>
        {/if}
        <div class="create">
          <Select
            label="Expires after"
            options={EXPIRY_OPTIONS}
            bind:value={days}
          />
          <Button loading={busy} onclick={() => void create()}>
            Create link
          </Button>
        </div>
      {/if}
    </div>
  {/if}
</section>

<style>
  .sharing {
    margin-block-start: var(--space-4);
  }
  h3 {
    margin: 0 0 var(--space-2);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  ul {
    list-style: none;
    margin: 0 0 var(--space-3);
    padding: 0;
  }
  /* Who on the first line, the access below, the remove button beside both. */
  li {
    display: grid;
    grid-template-columns: 1fr auto;
    align-items: center;
    column-gap: var(--space-2);
    padding-block: var(--space-1);
  }
  li > :global(:last-child) {
    grid-column: 2;
    grid-row: 1 / span 2;
  }
  .who {
    flex: 1;
    min-inline-size: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .meta,
  .note {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .created,
  .create {
    display: grid;
    gap: var(--space-2);
    margin-block-end: var(--space-3);
  }
</style>
