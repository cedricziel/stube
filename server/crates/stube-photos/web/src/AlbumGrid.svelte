<script lang="ts">
  import type { ApiAccess } from "@stube/sdk";
  import { CoverGrid, type Point } from "@stube/ui";
  import type { AskAlbum } from "./album-actions.ts";
  import { coverUrl, newLabel, type AlbumSummary } from "./albums.ts";

  /** The albums of a list as tiles: cover, title and one line under them. */
  let {
    api,
    items,
    onopen,
    caption,
    marker = newLabel,
    onmenu,
  }: {
    api: ApiAccess;
    items: readonly AlbumSummary[];
    onopen: (id: string) => void;
    /** The line under an album's title. */
    caption: (album: AlbumSummary) => string;
    /** What the tile says is new, or null. */
    marker?: (album: AlbumSummary) => string | null;
    onmenu?: AskAlbum | undefined;
  } = $props();
</script>

<CoverGrid
  items={items.map((album) => ({
    key: album.id,
    title: album.title,
    caption: caption(album),
    cover: album.cover ? coverUrl(api, album.cover) : null,
    marker: marker(album),
  }))}
  icon="photos"
  keyAttribute="data-album-id"
  {onopen}
  onmenu={(id: string, at: Point) => {
    const album = items.find((item) => item.id === id);
    return album !== undefined && (onmenu?.(album, at) ?? false);
  }}
/>
