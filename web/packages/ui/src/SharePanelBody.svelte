<script lang="ts">
  import type { AccessGained, AccessKept } from "./sharing.ts";
  import type { SharedCollection } from "./share-questions.ts";
  import { type ModuleContext, ProblemError } from "@stube/sdk";
  import { tick, untrack } from "svelte";
  import Button from "./Button.svelte";
  import { uiTexts } from "./texts/index.ts";
  import IconButton from "./IconButton.svelte";
  import Select from "./Select.svelte";
  import Spinner from "./Spinner.svelte";
  import TextField from "./TextField.svelte";
  import {
    type Member,
    type Share,
    type ShareLink,
    allowed,
    changeShare,
    createLink,
    listMembers,
    objectLinks,
    objectShares,
    share as grant,
    unshare,
  } from "./sharing.ts";

  const texts = uiTexts();
  const t = texts.share;
  let {
    ctx,
    object,
    formats,
    roles = { viewer: t.canView, editor: t.canEdit },
    links: withLinks = true,
    people = true,
    password: withPassword = false,
    everyone = false,
    changeRoles = false,
    onchange,
    heading = true,
    collection,
    onasking,
    confirmRemove: askRemove,
    confirmShare: askShare,
  }: {
    ctx: ModuleContext;
    object: string;
    /** How the window writes a date. */
    formats: { date(iso: string): string };
    /**
     * The roles an object can be shared as, by id and the words for it. The first is offered first;
     * with `changeRoles`, each gives more than the one before it.
     */
    roles?: Readonly<Record<string, string>>;
    /** Whether the object can have view links; an album cannot. */
    links?: boolean;
    /** Whether it can be shared with household members. A photo cannot: it takes links only. */
    people?: boolean;
    /** Offers a password, optional, for a new link. */
    password?: boolean;
    /**
     * Shares with household members, as an album is: offers "Everyone in the household" after the
     * people, leaves guests out, and says that people who join later see it too.
     */
    everyone?: boolean;
    /** “members” restricts edits to versioned grants naming a household member. */
    changeRoles?: boolean | "members";
    /**
     * Called after a share was added, changed or removed, or a link made or revoked, and the list
     * was read again. When the panel
     * was left meanwhile, it is called once the server answered, also with a failure: a lost answer
     * says nothing of what the server did.
     */
    onchange?: (() => void) | undefined;
    /** Shows the "Sharing" heading; a dialog that already has a title leaves it out. The section keeps its name. */
    heading?: boolean;
    /**
     * Asks both questions below in the words for a collection, such as an address book. Nobody is
     * chosen from the start then.
     */
    collection?: SharedCollection | undefined;
    /** Tells whether a question is open, so that a dialog around the panel hides its own button. */
    onasking?: ((open: boolean) => void) | undefined;
    /**
     * The question asked before a share is removed, naming who loses it. Without one it is removed
     * at once.
     */
    confirmRemove?: ((who: string, kept: AccessKept) => string) | undefined;
    /**
     * The question asked before someone gets access or a stronger role, naming what they gain.
     * Without one it is given at once. A weaker role is never asked about.
     */
    confirmShare?: ((gained: AccessGained) => string) | undefined;
  } = $props();
  const confirmRemove = $derived(
    askRemove ??
      (collection &&
        ((who: string, kept: AccessKept) => t.loses(who, kept, collection))),
  );
  const confirmShare = $derived(
    askShare ??
      (collection && ((gained: AccessGained) => t.gains(gained, collection))),
  );

  type Asked =
    | { readonly about: "remove"; readonly id: string }
    | { readonly about: "raise"; readonly id: string; readonly role: string }
    | {
        readonly about: "share";
        readonly subject: string;
        readonly role: string;
      };
  /** The one question that is open. What a yes does is kept here, whatever is chosen since. */
  let asking = $state.raw<Asked | null>(null);
  $effect(() => {
    onasking?.(asking !== null);
  });
  let list: HTMLElement | undefined = $state();
  let picker: HTMLElement | undefined = $state();

  /** Closes the question and goes back to the control that opened it. */
  async function answered(asked: Asked): Promise<void> {
    asking = null;
    await tick();
    const control =
      asked.about === "share"
        ? picker?.querySelector<HTMLElement>(":scope > button")
        : list?.querySelector<HTMLElement>(
            `[data-share="${asked.id}"] ${asked.about === "raise" ? '[role="combobox"]' : "> :last-child"}`,
          );
    control?.focus();
  }

  /** Escape closes the question alone, not a dialog around the panel. */
  const escapeBacksOut = (asked: Asked) => (event: KeyboardEvent) => {
    if (event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    void answered(asked);
  };

  const focus = (node: HTMLElement) => {
    node.querySelector("button")?.focus();
  };

  const EXPIRY_OPTIONS = [1, 7, 30].map((days) => ({
    value: String(days),
    label: texts.links.days(days),
  }));
  const DAY = 86_400_000;
  const EVERYONE = t.everyone;

  interface Access {
    readonly canShare: boolean;
    readonly shares: readonly Share[];
    readonly links: readonly ShareLink[];
    /** Subject ids to display names, as far as the core resolves them; it resolves no account. */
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
  /** The password for the next link; empty makes one without. */
  let secret = $state("");
  /** A link the member made earlier: said for an object that takes links alone. */
  const ownLink = $derived(
    !people &&
      !created &&
      access !== null &&
      access !== "failed" &&
      access.links.some((link) => link.created_by === ctx.session.accountId),
  );
  /** An object that takes links alone shows one step at a time: the form, or what there is. */
  let another = $state(false);
  const formOpen = $derived(
    people ||
      another ||
      (!created &&
        access !== null &&
        access !== "failed" &&
        access.links.length === 0),
  );
  let linkPart: HTMLElement | undefined = $state();
  /** Focus follows the step, as the button that was pressed has gone. */
  async function focusStep(): Promise<void> {
    await tick();
    const step = formOpen
      ? ".create input, .create button"
      : ".created button, .another";
    linkPart?.querySelector<HTMLElement>(step)?.focus();
  }
  // The server refuses a shorter one.
  const tooShort = $derived(secret !== "" && Array.from(secret).length < 12);
  /** Everyone in the household, which also names the accounts among the shares. */
  let household = $state.raw<readonly Member[] | "failed">([]);
  /** Members other than the caller, to share with. */
  const members = $derived(
    household === "failed"
      ? household
      : household.filter((m) => m.id !== ctx.session.accountId),
  );
  const accounts = $derived(
    new Map(
      household === "failed"
        ? []
        : household.map((m) => [m.id, m.display_name]),
    ),
  );
  /** Members who don't have a share of their own yet; an album is never offered to a guest. */
  const candidates = $derived.by(() => {
    if (members === "failed" || typeof access !== "object" || !access)
      return [];
    const have = new Set(access.shares.map((s) => s.subject));
    return members.filter(
      (m) => !have.has(m.id) && !(everyone && m.role === "guest"),
    );
  });
  let picked = $state<string | undefined>();
  /** The household as a subject: it is shared with as one audience, and the core says which of its members. */
  const householdId = untrack(() => ctx.session.householdId);
  const hasHousehold = $derived(
    typeof access === "object" &&
      access?.shares.some((s) => s.subject === householdId) === true,
  );
  /** Who can be picked: each member, then the household as a whole when offered and not shared with yet. */
  const choices = $derived([
    ...candidates.map((m) => ({ value: m.id, label: m.display_name })),
    ...(everyone && !hasHousehold
      ? [{ value: householdId, label: EVERYONE }]
      : []),
  ]);
  /** The household is only ever picked on purpose: one click must not share with everyone. */
  const person = $derived(
    choices.some((c) => c.value === picked)
      ? picked
      : collection
        ? undefined
        : candidates[0]?.id,
  );
  let role = $state(untrack(() => Object.keys(roles)[0] ?? "viewer"));
  let sharing = $state(false);
  let busy = $state(false);
  /** Ids being removed, so a second click doesn't send a second delete. */
  let removing = $state<ReadonlySet<string>>(new Set());
  const roleIds = $derived(Object.keys(roles));
  const roleOptions = $derived(
    Object.entries(roles).map(([value, label]) => ({ value, label })),
  );
  const changeable = $derived(changeRoles && roleIds.length > 1);
  function canChange(share: Share): boolean {
    if (!changeable || !Object.hasOwn(roles, share.role)) return false;
    return (
      changeRoles === true || (!!share.etag && accounts.has(share.subject))
    );
  }

  /** The role last chosen for a share, by its id, until the server has it. */
  let wanted = $state.raw<ReadonlyMap<string, string>>(new Map());

  // The panel is made per object (App keys it); leaving it cancels what it reads. A change of who
  // has access is sent to the end: cancelled, nobody would know whether the server made it.
  const leave = new AbortController();
  const untilClosed = untrack(() => ctx.signal);
  const signal = AbortSignal.any([untilClosed, leave.signal]);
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
      // The member list feeds the picker and names accounts; without it, links still work.
      if (people)
        void listMembers(ctx.api, signal).then(
          (all) => {
            household = all;
          },
          (error: unknown) => {
            if (signal.aborted) return;
            console.error(error);
            household = "failed";
          },
        );
      const [shares, links] = await Promise.all([
        people ? objectShares(ctx.api, object, signal).then(visible) : [],
        withLinks ? objectLinks(ctx.api, object, signal) : [],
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
    let reason: string | undefined;
    if (error instanceof ProblemError) {
      // The UI guidance asks for both; a detail that repeats the title is said once.
      const detail = error.detail?.trim();
      reason =
        detail === undefined || detail === "" || detail === error.title
          ? error.title
          : `${error.title} — ${detail}`;
    }
    ctx.toast(t.failed(action, reason), { kind: "error" });
  }

  /** Says that somebody else was faster; the list is read again after it. */
  function overtaken(message: string): void {
    if (!signal.aborted) ctx.toast(message, { kind: "error" });
  }

  /** The latest reload of each list; an older answer that arrives later is dropped. */
  const latest = { shares: 0, "share-links": 0 };

  /** Keep the previous list on transient failures, but drop both lists on lost access. */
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
      if (signal.aborted) return;
      // A newer request may fail offline, so any denial invalidates cached access.
      if (
        error instanceof ProblemError &&
        [401, 403, 404].includes(error.status)
      ) {
        access = NONE;
        created = null;
        wanted = new Map();
        return;
      }
      console.error(error);
    }
  }

  async function create(): Promise<void> {
    busy = true;
    try {
      const expires = new Date(Date.now() + Number(days) * DAY).toISOString();
      // Files' links are view-only (files-sharing "Share links are view-only").
      const link = await createLink(
        ctx.api,
        object,
        "viewer",
        expires,
        signal,
        secret || undefined,
      );
      secret = "";
      created = { id: link.id, url: link.url };
      another = false;
    } catch (error) {
      failed(error, texts.links.notCreated);
      return;
    } finally {
      busy = false;
    }
    await reload("share-links");
    if (!people && !leave.signal.aborted) void focusStep();
    onchange?.();
  }

  async function shareWith(subject: string, given: string): Promise<void> {
    sharing = true;
    try {
      await grant(
        ctx.api,
        object,
        subject,
        given,
        untilClosed,
        subject === householdId ? "members" : undefined,
      );
      // Busy until the list knows: meanwhile the person still looks shareable.
      await reload("shares");
      // The next person starts at the first role again, not at what the last one was given.
      if (changeable) role = roleIds[0] ?? role;
      onchange?.();
    } catch (error) {
      failed(error, t.notShared);
      if (leave.signal.aborted) onchange?.();
    } finally {
      sharing = false;
    }
  }

  /**
   * Gives a share another role. A server that lists no `etag` cannot change a share: there it is
   * shared again with the same subject, which keeps the share, but brings back one that somebody
   * removed meanwhile. A choice made while one is sent is sent after it, so the last one holds.
   */
  async function changeRole(share: Share, next: string): Promise<void> {
    const legacy = changeRoles === true;
    const { id, subject } = share;
    if (removing.has(id)) return;
    // Read before the first wait: once the panel is left, its props may be another object's.
    const about = object;
    const sending = wanted.has(id);
    wanted = new Map([...wanted, [id, next]]);
    if (sending) return;
    let etag = share.etag;
    try {
      for (
        let sent: string | undefined;
        wanted.has(id) && wanted.get(id) !== sent;
      ) {
        sent = wanted.get(id) ?? next;
        let now: Partial<Share> = { role: sent };
        if (etag === undefined) {
          if (!legacy) break;
          await grant(
            ctx.api,
            about,
            subject,
            sent,
            untilClosed,
            share.audience ?? undefined,
            share.expires_at,
          );
        } else {
          now = await changeShare(ctx.api, id, etag, sent, untilClosed);
          etag = now.etag;
        }
        // Known without the list, which may fail to load.
        if (typeof access === "object" && access)
          access = {
            ...access,
            shares: access.shares.map((s) =>
              s.id === id ? { ...s, ...now } : s,
            ),
          };
        await reload("shares");
      }
    } catch (error) {
      const status =
        etag !== undefined && error instanceof ProblemError ? error.status : 0;
      const who =
        typeof access === "object" && access
          ? subjectOf(share, access.names)
          : t.someone;
      if (status === 404) overtaken(t.removedMeanwhile(who));
      else if (status === 412) overtaken(t.changedMeanwhile(who));
      else failed(error, t.notChanged);
      // The answer may be lost and the change made: the list says which role holds.
      await reload("shares");
    } finally {
      wanted = new Map([...wanted].filter(([share]) => share !== id));
    }
    onchange?.();
  }

  /** What others keep once [share] is gone, for the question before it goes. */
  function keptAfter(share: Share): AccessKept {
    const none = {
      household: false,
      throughEveryone: false,
      losesAdding: false,
      named: false,
    };
    if (!everyone || typeof access !== "object" || !access) return none;
    if (share.subject === householdId) {
      return {
        ...none,
        household: true,
        named: access.shares.some((s) => s.subject !== householdId),
      };
    }
    const all = access.shares.find((s) => s.subject === householdId);
    // Where the members could not be read, saying access goes would claim more than is known.
    const member =
      household !== "failed" && household.find((m) => m.id === share.subject);
    if (!all || (member && member.role === "guest")) return none;
    return {
      ...none,
      throughEveryone: true,
      losesAdding: roleIds.indexOf(share.role) > roleIds.indexOf(all.role),
    };
  }

  /** Whether the person is a guest, as far as the list of members says. */
  const isGuest = (subject: string | undefined): boolean =>
    household !== "failed" &&
    household.find((m) => m.id === subject)?.role === "guest";

  /** Takes a role chosen on a share's row, and asks first when it is a stronger one. */
  function choose(share: Share, next: string): void {
    const from = wanted.get(share.id) ?? share.role;
    if (confirmShare && roleIds.indexOf(next) > roleIds.indexOf(from))
      asking = { about: "raise", id: share.id, role: next };
    else void changeRole(share, next);
  }

  /** The words for a role the household share gives this person beyond their own, if it does. */
  function householdGives(share: Share): string | undefined {
    if (!everyone || typeof access !== "object" || !access) return undefined;
    const member =
      household !== "failed" && household.find((m) => m.id === share.subject);
    if (!member || member.role === "guest") return undefined;
    const all = access.shares.find((s) => s.subject === householdId);
    return all && roleIds.indexOf(all.role) > roleIds.indexOf(share.role)
      ? roles[all.role]
      : undefined;
  }

  async function remove(
    kind: "shares" | "share-links",
    id: string,
  ): Promise<void> {
    if (removing.has(id)) return;
    removing = new Set([...removing, id]);
    try {
      await unshare(ctx.api, kind, id, untilClosed);
    } catch (error) {
      // Gone already, as when the person left it themselves: the list says the rest.
      if (!(error instanceof ProblemError && error.status === 404)) {
        failed(error, t.notRemoved);
        if (leave.signal.aborted) onchange?.();
        return;
      }
    } finally {
      removing = new Set([...removing].filter((r) => r !== id));
    }
    if (created?.id === id) created = null;
    await reload(kind);
    if (!people && !leave.signal.aborted) void focusStep();
    onchange?.();
  }

  /**
   * Shares without link subjects: links are listed on their own. With `everyone`, the household
   * follows the people, as it does among the choices.
   */
  function visible(shares: readonly Share[]): Share[] {
    const listed = shares.filter(
      (s) => !s.subject.startsWith("stube:core:link:"),
    );
    if (!everyone) return listed;
    const all = (s: Share): boolean => s.subject === householdId;
    return [...listed.filter((s) => !all(s)), ...listed.filter(all)];
  }

  /** Who a share names; a household share says which of its members. */
  function subjectOf(share: Share, names: ReadonlyMap<string, string>): string {
    const name = share.subject
      ? (accounts.get(share.subject) ?? names.get(share.subject))
      : undefined;
    if (share.audience === "everyone") return t.allOf(name);
    if (share.audience === "members")
      return everyone ? EVERYONE : t.membersOf(name);
    return name ?? t.someone;
  }

  async function copy(url: string): Promise<void> {
    try {
      await navigator.clipboard.writeText(url);
      ctx.toast(texts.links.copied);
    } catch {
      ctx.toast(texts.links.notCopied, { kind: "error" });
    }
  }
</script>

{#snippet question(asked: Asked, text: string, yes: string, run: () => void)}
  <div role="group" aria-label={text}>
    <p>{text}</p>
    <div class="answers" {@attach focus}>
      <Button
        onkeydown={escapeBacksOut(asked)}
        onclick={() => void answered(asked)}
      >
        {t.cancel}
      </Button>
      <Button
        variant={asked.about === "remove" ? "danger" : "primary"}
        onkeydown={escapeBacksOut(asked)}
        onclick={run}
      >
        {yes}
      </Button>
    </div>
  </div>
{/snippet}

<section class="sharing" aria-label={t.label}>
  {#if heading}<h3>{t.label}</h3>{/if}
  {#if access === null}
    <Spinner label={t.loading} />
  {:else if access === "failed"}
    <p class="note" data-ready>{t.unread}</p>
  {:else}
    <div data-ready>
      {#if !access.canShare}
        <p class="note">
          {t.forbidden}
        </p>
      {:else}
        {#if everyone && access.shares.length === 0}
          <p class="note">
            {withLinks ? t.onlyYou : t.nobody}
          </p>
        {/if}
        {#if access.shares.length > 0}
          <ul bind:this={list}>
            {#each access.shares as share (share.id)}
              {const who = $derived(subjectOf(share, access.names))}
              {const more = $derived(householdGives(share))}
              {const asked = $derived(
                asking && asking.about !== "share" && asking.id === share.id
                  ? asking
                  : null,
              )}
              {#if asked?.about === "remove" && confirmRemove}
                <li class="asking">
                  {@render question(
                    asked,
                    confirmRemove(who, keptAfter(share)),
                    t.stop,
                    () => {
                      asking = null;
                      void remove("shares", share.id);
                    },
                  )}
                </li>
              {:else if asked?.about === "raise" && confirmShare}
                <li class="asking">
                  {@render question(
                    asked,
                    confirmShare({
                      who,
                      household: share.subject === householdId,
                      guest: isGuest(share.subject),
                      role: asked.role,
                      raised: true,
                    }),
                    t.give,
                    () => {
                      void changeRole(share, asked.role);
                      void answered(asked);
                    },
                  )}
                </li>
              {:else}
                {const editable = $derived(canChange(share))}
                <li class={{ changes: editable }} data-share={share.id}>
                  <span class="who">{who}</span>
                  {#if editable}
                    <Select
                      label={t.accessOf(who)}
                      hideLabel
                      options={roleOptions}
                      disabled={removing.has(share.id)}
                      bind:value={
                        () => wanted.get(share.id) ?? share.role,
                        (next) => {
                          choose(share, next);
                        }
                      }
                    />
                  {:else}
                    <span class="meta">{roles[share.role] ?? share.role}</span>
                  {/if}
                  {#if everyone && isGuest(share.subject)}
                    <span class="meta">{t.guest}</span>
                  {/if}
                  {#if more}
                    <span class="meta">{t.through(more)}</span>
                  {/if}
                  <IconButton
                    label={t.removeOf(who)}
                    icon="close"
                    size="sm"
                    disabled={removing.has(share.id) || wanted.has(share.id)}
                    onclick={() => {
                      if (confirmRemove)
                        asking = { about: "remove", id: share.id };
                      else void remove("shares", share.id);
                    }}
                  />
                </li>
              {/if}
            {/each}
          </ul>
        {/if}
        <div bind:this={linkPart}>
          {#if ownLink}
            <p class="note">
              {texts.links.existing}
            </p>
          {/if}
          {#if withLinks && access.links.length > 0}
            <ul>
              {#each access.links as link (link.id)}
                <li>
                  <span class="who">
                    {link.role === "uploader"
                      ? texts.links.upload
                      : texts.links.view}
                  </span>
                  <span class="meta">
                    {link.id === created?.id
                      ? `${texts.links.justMade} · `
                      : ""}{texts.links.until(
                      link.expires_at
                        ? formats.date(link.expires_at)
                        : undefined,
                      !people && link.has_password,
                    )}
                  </span>
                  {#if people}
                    <IconButton
                      label={texts.links.revoke}
                      icon="close"
                      size="sm"
                      disabled={removing.has(link.id)}
                      onclick={() => void remove("share-links", link.id)}
                    />
                  {:else}
                    <Button
                      variant="quiet"
                      loading={removing.has(link.id)}
                      onclick={() => void remove("share-links", link.id)}
                    >
                      {texts.links.end}
                    </Button>
                  {/if}
                </li>
              {/each}
            </ul>
          {/if}
          {#if withLinks && created}
            {const url = $derived(created.url)}
            <div class="created">
              <TextField
                label={people ? texts.links.new : texts.links.link}
                value={url}
                readonly
              />
              <Button
                variant={people || formOpen ? "secondary" : "primary"}
                onclick={() => void copy(url)}
              >
                {texts.links.copy}
              </Button>
              <p class="note">{texts.links.once}</p>
            </div>
          {/if}
          {#if !people}
            <!-- Links only. -->
          {:else if members === "failed"}
            <p class="note">{t.membersUnread}</p>
          {:else if asking?.about === "share" && confirmShare}
            {const asked = $derived(asking)}
            <div class="asking">
              {@render question(
                asked,
                confirmShare({
                  who:
                    asked.subject === householdId
                      ? EVERYONE
                      : (accounts.get(asked.subject) ?? t.someone),
                  household: asked.subject === householdId,
                  guest: isGuest(asked.subject),
                  role: asked.role,
                  raised: false,
                }),
                t.share,
                () => {
                  void shareWith(asked.subject, asked.role);
                  void answered(asked);
                },
              )}
            </div>
          {:else if choices.length > 0}
            <div class="create" bind:this={picker}>
              <Select
                label={everyone ? t.with : t.person}
                options={choices}
                value={person}
                placeholder={texts.share.choose}
                onchange={(id: string) => {
                  picked = id;
                }}
              />
              {#if roleIds.length > 1}
                <Select
                  label={t.access}
                  options={roleOptions}
                  bind:value={role}
                />
              {/if}
              <Button
                loading={sharing}
                disabled={person === undefined}
                onclick={() => {
                  if (!person) return;
                  if (confirmShare)
                    asking = { about: "share", subject: person, role };
                  else void shareWith(person, role);
                }}
              >
                {t.share}
              </Button>
            </div>
          {/if}
          {#if everyone && !asking}
            <p class="note">
              {t.everyoneNote}
            </p>
          {/if}
          {#if withLinks && formOpen}
            <div class="create">
              {#if withPassword}
                <TextField
                  label={texts.links.password}
                  type="password"
                  autocomplete="new-password"
                  description={texts.links.passwordRule}
                  bind:value={secret}
                />
              {/if}
              <Select
                label={texts.links.lasts}
                options={EXPIRY_OPTIONS}
                bind:value={days}
              />
              <Button
                variant={people ? "secondary" : "primary"}
                loading={busy}
                disabled={tooShort}
                onclick={() => void create()}
              >
                {texts.links.create}
              </Button>
            </div>
          {:else if withLinks}
            <Button
              variant="quiet"
              class="another"
              onclick={() => {
                another = true;
                void focusStep();
              }}
            >
              {texts.links.new}
            </Button>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</section>
