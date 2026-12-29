<script lang="ts">
  import { texts } from "../../texts/index.ts";

  /** The link the camera opens; it holds the key, so it stays in this page. */
  let { text }: { text: string } = $props();

  // Loaded only once there is something to draw.
  const drawn = $derived(
    import("uqr").then(({ encode }) => {
      const { size, data } = encode(text, { border: 4 });
      const dark = data.flatMap((row, y) =>
        row.flatMap((on, x) =>
          on ? [`M${String(x)} ${String(y)}h1v1h-1z`] : [],
        ),
      );
      return { size, path: dark.join("") };
    }),
  );
</script>

{#await drawn then code}
  <!-- Dark on light in every theme, with the quiet zone a camera needs. -->
  <svg
    role="img"
    aria-label={texts().password.qrCode}
    viewBox="0 0 {code.size} {code.size}"
    shape-rendering="crispEdges"
  >
    <rect width={code.size} height={code.size} fill="white" />
    <path d={code.path} fill="black" />
  </svg>
{:catch}
  <!-- The key and the link beside it work without the picture. -->
{/await}

<style>
  svg {
    inline-size: 12rem;
    max-inline-size: 100%;
    block-size: auto;
  }
</style>
