<script lang="ts" module>
  import type { ReauthPurpose } from "./reauth.ts";

  /**
   * One pending question. `answer` runs inside the click, so the popup may open, and only its
   * first call counts.
   */
  export interface ReauthRequest {
    readonly purpose: ReauthPurpose;
    /** The app's display name, for `scope`. */
    readonly app?: string | undefined;
    answer(ok: boolean): void;
  }
</script>

<script lang="ts">
  import { Button, Dialog } from "@stube/ui";

  let { request }: { request: ReauthRequest | null } = $props();

  const texts = $derived.by(() => {
    switch (request?.purpose) {
      case "admin":
        return {
          title: "Sign in as administrator",
          description:
            "Administration needs a fresh sign-in with an administrator account.",
          action: "Sign in",
        };
      case "scope":
        return {
          title: `Allow access to ${request.app ?? "this app"}`,
          description: `Your sign-in does not include ${request.app ?? "this app"} yet.`,
          action: "Allow access",
        };
      default:
        return {
          title: "Confirm it's you",
          description: "This change needs a recent sign-in.",
          action: "Continue",
        };
    }
  });

  // Clicking a button also closes the dialog; `answer` keeps the first call.
  const answer = (ok: boolean): void => request?.answer(ok);
</script>

{#if request}
  <Dialog
    open
    title={texts.title}
    description={texts.description}
    onclose={() => {
      answer(false);
    }}
  >
    {#snippet actions()}
      <Button
        onclick={() => {
          answer(false);
        }}
      >
        Cancel
      </Button>
      <Button
        variant="primary"
        onclick={() => {
          answer(true);
        }}
      >
        {texts.action}
      </Button>
    {/snippet}
  </Dialog>
{/if}
