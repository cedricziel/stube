<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { onMount } from "svelte";
  import { texts } from "../texts/index.ts";
  import HomeList from "./HomeList.svelte";
  import { type NewPhotos, newPhotos } from "./new-photos.ts";
  import NewPhotosCard from "./NewPhotos.svelte";
  import { type RecentFile, recentFiles } from "./recent-files.ts";
  import RecentFiles from "./RecentFiles.svelte";
  import {
    arrange,
    type Counts,
    type Entry,
    type Group,
    type Kind,
    readToday,
  } from "./today.ts";

  const t = texts();

  /** How long a part waits for the ones that come before it. */
  const HOLD_MS = 1000;

  type Part = "today" | "photos" | "files";

  let {
    api,
    account,
    household,
    locale,
    calendar,
    tasks,
    photos,
    files,
    onopen,
    onlink,
    ontoday,
  }: {
    api: Pick<ModuleContext["api"], "fetch" | "mediaUrl">;
    /** The person's own account, as tasks name it. */
    account: string;
    /** The household the page was loaded in. */
    household: string;
    locale: string;
    /** The names of the apps that know about today, when they are there for this person. */
    calendar: string | undefined;
    tasks: string | undefined;
    /** Whether each part's app is there for this person. */
    photos: boolean;
    files: boolean;
    onopen: (id: string) => void;
    /** Opens what this page already knows the place of. */
    onlink: (link: string) => void;
    /** Says what there is today; nothing when there is nothing, or it is not known. */
    ontoday: (counts: Counts | undefined) => void;
  } = $props();

  let today = $state.raw<readonly Group[]>([]);
  const apps = $derived({ calendar, tasks });

  let news = $state.raw<NewPhotos | null>(null);
  let recent = $state.raw<readonly RecentFile[]>([]);
  let now = $state.raw(new Date());
  /**
   * The parts in the order they first showed. A part is only ever added at the end, so nothing
   * that shows moves under a finger.
   */
  let order = $state.raw<readonly Part[]>([]);

  function place(part: Part, shows: boolean): void {
    now = new Date();
    if (!shows) order = order.filter((other) => other !== part);
    else if (!order.includes(part)) order = [...order, part];
  }

  /** A failed read leaves its part away; the greeting and the apps do not depend on it. */
  async function quietly<T>(
    read: Promise<T>,
    signal: AbortSignal,
  ): Promise<T | undefined> {
    try {
      return await read;
    } catch (error) {
      if (!signal.aborted) console.warn(error);
      return undefined;
    }
  }

  /** Done once the part is in its place. A slow app is added below what is there. */
  async function readDay(
    hold: Promise<unknown>,
    signal: AbortSignal,
  ): Promise<void> {
    const at = new Date();
    const found: [Kind, readonly Entry[]][] = [];
    const of = (kind: Kind) => found.find(([of]) => of === kind)?.[1] ?? [];
    const kinds = (["calendar", "tasks"] as const).filter((kind) => apps[kind]);
    const all = Promise.all(
      kinds.map(async (kind) => {
        const who = { account, household, locale, now: at };
        const entries = await quietly(
          readToday(kind, api, who, signal),
          signal,
        );
        found.push([kind, entries ?? []]);
      }),
    );
    const show = (groups: readonly Group[]): void => {
      if (signal.aborted) return;
      today = groups;
      place("today", groups.length > 0);
      const due = of("tasks");
      ontoday(
        groups.length
          ? {
              calendar: of("calendar").length,
              tasks: due.length,
              late: due.every(({ late }) => late !== undefined),
            }
          : undefined,
      );
    };
    // What shows already stays until the whole answer.
    await (today.length ? all : Promise.race([all, hold]));
    const first = found.length;
    const waits =
      kinds.includes("tasks") && !found.some(([kind]) => kind === "tasks");
    const groups = arrange([], found.slice(0, first), waits);
    show(groups);
    if (first < kinds.length)
      void all.then(() => {
        show(arrange(groups, found.slice(first)));
      });
  }

  async function readPhotos(
    before: Promise<unknown>,
    hold: Promise<unknown>,
    signal: AbortSignal,
  ): Promise<void> {
    const found = await quietly(newPhotos(api, household, signal), signal);
    await Promise.race([before, hold]);
    if (signal.aborted) return;
    news = found ?? null;
    place("photos", news !== null);
  }

  async function readFiles(
    before: Promise<unknown>,
    hold: Promise<unknown>,
    signal: AbortSignal,
  ): Promise<void> {
    // Photos that waited just as long go first.
    const held = Promise.race([
      before,
      hold.then(() => new Promise((done) => setTimeout(done))),
    ]);
    const found = await quietly(recentFiles(api, household, signal), signal);
    await held;
    if (signal.aborted) return;
    recent = found ?? [];
    place("files", recent.length > 0);
  }

  // Reads when Home shows and when the page comes back. A late answer is dropped.
  onMount(() => {
    let run: AbortController | undefined;
    const again = (): void => {
      run?.abort();
      const { signal } = (run = new AbortController());
      const hold = new Promise((done) => setTimeout(done, HOLD_MS));
      const day = readDay(hold, signal);
      const photosRead = photos ? readPhotos(day, hold, signal) : day;
      if (files) void readFiles(Promise.all([day, photosRead]), hold, signal);
    };
    const shown = (): void => {
      if (document.visibilityState === "visible") again();
    };
    again();
    document.addEventListener("visibilitychange", shown);
    return () => {
      run?.abort();
      ontoday(undefined);
      document.removeEventListener("visibilitychange", shown);
    };
  });
</script>

{#each order as part (part)}
  {#if part === "today"}
    <HomeList
      part="today"
      title={t.home.today.title}
      rows={today.flatMap(({ shown }) => shown)}
      onopen={(id) => {
        const entry = today
          .flatMap(({ shown }) => shown)
          .find((entry) => entry.id === id);
        if (entry) onlink(entry.link);
      }}
    >
      {#snippet more()}
        {#each today.filter(({ rest }) => rest > 0) as { kind, rest } (kind)}
          <Button
            variant="quiet"
            onclick={() => {
              onlink("/" + kind);
            }}
          >
            {t.home.today.more(rest, apps[kind] ?? "")}
          </Button>
        {/each}
      {/snippet}
    </HomeList>
  {:else if part === "files"}
    <RecentFiles files={recent} {now} {locale} {onopen} />
  {:else if news}
    <NewPhotosCard
      {news}
      {now}
      {locale}
      {onopen}
      onempty={() => {
        place("photos", false);
      }}
    />
  {/if}
{/each}
