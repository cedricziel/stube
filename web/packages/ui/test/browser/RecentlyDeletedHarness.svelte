<script lang="ts">
  import RecentlyDeleted from "../../src/RecentlyDeleted.svelte";
  import type {
    RecentlyDeletedOutcome,
    RecentlyDeletedPage,
    RecentlyDeletedTexts,
  } from "../../src/recently-deleted.ts";

  interface Row {
    readonly id: string;
    readonly name: string;
    readonly note: string;
    readonly replaced: boolean;
  }

  let {
    load,
    restore,
    about,
    asks = (row: Row) => row.replaced,
    texts,
    unreadableType,
    signal = new AbortController().signal,
    done,
  }: {
    load: (cursor?: string) => Promise<RecentlyDeletedPage<Row>>;
    restore: (row: Row, key: string) => Promise<unknown>;
    about: (row: Row) => string;
    asks?: (row: Row) => boolean;
    texts: RecentlyDeletedTexts;
    unreadableType: string;
    signal?: AbortSignal;
    done: (outcome: RecentlyDeletedOutcome) => void;
  } = $props();
</script>

<RecentlyDeleted
  {load}
  {restore}
  {about}
  {asks}
  {texts}
  {unreadableType}
  {signal}
  {done}
/>
