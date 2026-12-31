/**
 * `ctx.objects.save` of a link's page (design D27): the browser downloads the file or folder
 * itself, from a form that posts the link's token, so the page holds none of it.
 */
import { type ApiAccess, ProblemError, type SaveResult } from "@stube/sdk";
import { createApiClient } from "@stube/sdk/client";
import type { paths } from "@stube/sdk/openapi";

const OBJECT = /^stube:files:(file|folder):([0-9a-f-]{36})$/;
/** A second press within this time is the same wish as the first. */
const AGAIN = 5000;

const gone = (): ProblemError =>
  new ProblemError(
    { type: "urn:stube:problem:not-found", title: "Not found" },
    new Response(null, { status: 404 }),
  );

/** The form carries the token, and is gone from the page as soon as it is sent. */
function submit(action: string, token: string): void {
  const form = document.createElement("form");
  form.method = "post";
  form.enctype = "application/x-www-form-urlencoded";
  form.action = action;
  form.hidden = true;
  const field = document.createElement("input");
  field.type = "hidden";
  field.name = "access_token";
  field.value = token;
  form.append(field);
  document.body.append(form);
  form.submit();
  field.value = "";
  form.remove();
}

/** `api` sends the link's token; `token` is the one to post. */
export function linkSave(
  api: Pick<ApiAccess, "fetch">,
  token: () => Promise<string>,
): (object: string) => Promise<SaveResult> {
  const client = createApiClient<paths>(api);
  const started = new Set<string>();

  async function send(kind: string, id: string): Promise<void> {
    // A refused form leaves this page for one that says why, so ask first what this one can say.
    const { data: node } = await client.GET("/api/files/v1/nodes/{id}", {
      params: { path: { id } },
    });
    if (!node.available) throw gone();
    // eslint-disable-next-line stube/generated-client -- a form posts here, so the browser saves the bytes
    submit(`/api/files/v1/${kind}s/${id}/link-download`, await token());
  }

  return async (object) => {
    const [, kind, id] = OBJECT.exec(object) ?? [];
    if (!kind || !id) throw new Error("a shared link saves files and folders");
    if (started.has(object)) return { saved: false };
    started.add(object);
    try {
      await send(kind, id);
    } catch (error) {
      started.delete(object);
      throw error;
    }
    setTimeout(() => started.delete(object), AGAIN);
    return { saved: true };
  };
}
