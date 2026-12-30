import type { ApiAccess } from "@stube/sdk";

/** The address of a cover in a stored size: 128, 300, 600 or 1200 pixels. */
export const artworkUrl = (
  api: ApiAccess,
  artwork: string | null | undefined,
  size: 128 | 300 | 600 | 1200,
): string | null =>
  artwork
    ? // eslint-disable-next-line stube/generated-client -- the address of a picture
      api.mediaUrl(`/api/music/v1/artwork/${artwork}?size=${String(size)}`)
    : null;
