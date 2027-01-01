<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Menu, type MenuItem, type Point } from "@stube/ui";
  import { albumActions, type AlbumStep } from "./album-actions.ts";
  import type { AlbumSummary } from "./albums.ts";
  import { photosTexts } from "./texts/index.ts";
  import { features } from "./features.ts";
  import { offersDownload } from "./save-original.ts";

  /**
   * The menu of an album in a list. A download starts right there; everything else needs the album
   * as it is now, so its page opens and does it.
   */
  const texts = photosTexts();
  let {
    ctx,
    onopen,
    onstep,
  }: {
    ctx: ModuleContext;
    onopen: (id: string) => void;
    onstep: (step: AlbumStep) => void;
  } = $props();

  let asked = $state.raw<{ album: AlbumSummary; at: Point }>();
  const id = $props.id();

  export function ask(album: AlbumSummary, at: Point): boolean {
    asked = { album, at };
    return true;
  }

  async function save(album: string): Promise<void> {
    try {
      const { download } = await import("./download.ts");
      const outcome = await download(
        ctx.api,
        { album },
        ctx.signal,
        ctx.session.locale,
        texts,
      );
      if (ctx.signal.aborted) return;
      if (outcome.kind === "started")
        ctx.toast(texts.download.starting(outcome.coming));
      else if (outcome.kind === "nothing") ctx.toast(texts.download.nothing);
      else if (outcome.kind !== "file")
        ctx.toast(texts.download[outcome.kind], { kind: "error" });
    } catch {
      if (!ctx.signal.aborted)
        ctx.toast(texts.download.failed, { kind: "error" });
    }
  }

  const items = $derived.by((): MenuItem[] => {
    const album = asked?.album;
    if (!album) return [];
    return [
      {
        id: "open",
        label: texts.albumMenu.open,
        hint: "Enter",
        onselect: () => {
          onopen(album.id);
        },
      },
      ...albumActions(album, {
        sharing: features.sharing,
        download: album.count > 0 && offersDownload(ctx),
      }).map((action) => ({
        id: action,
        label: texts.albumActions[action],
        danger: action === "leave",
        onselect: () => {
          if (action === "download") void save(album.id);
          else onstep({ id: album.id, action });
        },
      })),
    ];
  });
</script>

<Menu
  id="{id}-album"
  label={texts.albumMenu.actionsFor(asked?.album.title ?? "")}
  {items}
  at={asked?.at ?? null}
  ontoggle={(opened: boolean) => {
    if (!opened) asked = undefined;
  }}
/>
