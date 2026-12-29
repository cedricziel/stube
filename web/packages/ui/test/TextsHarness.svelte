<script lang="ts">
  import type { UiTexts } from "@stube/ui";
  import { ProblemView, provideUiTexts, Spinner, UploadPanel } from "@stube/ui";
  import { ProblemError } from "@stube/sdk";
  import { untrack } from "svelte";

  let { texts }: { texts?: UiTexts } = $props();
  untrack(() => {
    if (texts) provideUiTexts(texts);
  });
  const problem = new ProblemError(
    { type: "urn:stube:problem:conflict", title: "x" },
    new Response(null, { status: 409 }),
  );
</script>

<Spinner />
<ProblemView {problem} onretry={() => undefined} />
<UploadPanel
  rows={[
    {
      id: "a",
      name: "brief.pdf",
      state: "failed",
      fraction: 0,
      error: "x",
    },
  ]}
  onretry={() => undefined}
  oncancel={() => undefined}
/>
