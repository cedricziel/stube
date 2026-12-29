<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { onMount } from "svelte";
  import { type NewPhotos, newPhotos } from "./new-photos.ts";
  import NewPhotosCard from "./NewPhotos.svelte";
  import { type RecentFile, recentFiles } from "./recent-files.ts";
  import RecentFiles from "./RecentFiles.svelte";

  /** How long the files wait, so that the photos can come first. */
  const HOLD_MS = 1000;

  type Part = "photos" | "files";

  let {
    api,
    household,
    locale,
    photos,
    files,
    onopen,
  }: {
    api: Pick<ModuleContext["api"], "fetch" | "mediaUrl">;
    /** The household the page was loaded in. */
    household: string;
    locale: string;
    /** Whether each part's app is there for this person. */
    photos: boolean;
    files: boolean;
    onopen: (id: string) => void;
  } = $props();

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

  async function readPhotos(signal: AbortSignal): Promise<void> {
    const found = await quietly(newPhotos(api, household, signal), signal);
    if (signal.aborted) return;
    news = found ?? null;
    place("photos", news !== null);
  }

  async function readFiles(
    photosRead: Promise<unknown>,
    signal: AbortSignal,
  ): Promise<void> {
    const held = Promise.race([
      photosRead,
      new Promise((done) => setTimeout(done, HOLD_MS)),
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
      const photosRead = photos ? readPhotos(signal) : Promise.resolve();
      if (files) void readFiles(photosRead, signal);
    };
    const shown = (): void => {
      if (document.visibilityState === "visible") again();
    };
    again();
    document.addEventListener("visibilitychange", shown);
    return () => {
      run?.abort();
      document.removeEventListener("visibilitychange", shown);
    };
  });
</script>

{#each order as part (part)}
  {#if part === "files"}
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
