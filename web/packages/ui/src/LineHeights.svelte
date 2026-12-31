<script lang="ts">
  let {
    body = $bindable(0),
    meta = $bindable(0),
  }: {
    /** The height of a line of body text in px. */
    body?: number;
    /** The height of a line of small text in px. */
    meta?: number;
  } = $props();
</script>

<!-- What a line of text needs now. The rows of a list have one height, and more of it when the
  phone or the browser shows larger text. -->
<span class="lines" aria-hidden="true">
  <span class="body" bind:clientHeight={body}>&nbsp;</span>
  <span class="meta" bind:clientHeight={meta}>&nbsp;</span>
</span>

<style>
  .lines {
    position: absolute;
    visibility: hidden;
    pointer-events: none;
  }

  .body,
  .meta {
    display: block;
  }

  .body {
    font: var(--type-body);
  }

  .meta {
    font: var(--type-meta);
  }
</style>
