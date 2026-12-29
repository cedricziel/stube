<script lang="ts">
  import { Button, Dialog } from "@stube/ui";
  import { texts } from "../texts/index.ts";
  import type { ReauthRequest } from "./reauth.ts";

  const t = texts();

  let { request }: { request: ReauthRequest | null } = $props();

  const words = $derived.by(() => {
    if (request?.waiting)
      return {
        title: t.reauth.waiting,
        description: t.reauth.waitingAdvice,
      };
    switch (request?.purpose) {
      case "admin":
        return {
          title: t.reauth.admin,
          description: t.reauth.adminAdvice,
          action: t.reauth.signIn,
        };
      case "scope":
        return {
          title: t.reauth.allow(request.app ?? t.reauth.thisApp),
          description: t.reauth.allowAdvice(request.app ?? t.reauth.thisApp),
          action: t.reauth.allowAction,
        };
      default:
        return {
          title: t.reauth.confirm,
          description: t.reauth.confirmAdvice,
          action: t.reauth.continue,
        };
    }
  });

  // Clicking a button also closes the dialog; `answer` keeps the first call.
  const answer = (ok: boolean): void => request?.answer(ok);
</script>

{#if request}
  <Dialog
    open
    title={words.title}
    description={words.description}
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
        {t.common.cancel}
      </Button>
      {#if words.action}
        <Button
          variant="primary"
          onclick={() => {
            answer(true);
          }}
        >
          {words.action}
        </Button>
      {/if}
    {/snippet}
  </Dialog>
{/if}
