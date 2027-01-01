import "../../../../../../web/packages/tokens/dist/tokens.css";
import "../../../../../../web/packages/tokens/dist/typography.css";
import { render, screen } from "@testing-library/svelte";
import { createTestContext } from "@stube/sdk/testing";
import { expect, it } from "vitest";
import { page } from "vitest/browser";
import SharedLinks from "../../src/SharedLinks.svelte";
import { de } from "../../src/texts/de.ts";
import { PHOTOS_TEXTS } from "../../src/texts/index.ts";

it("keeps_the_name_and_date_of_a_link_readable_on_a_narrow_phone", async () => {
  await page.viewport(320, 640);
  const link = {
    id: "stube:core:link:1",
    object: {
      id: "stube:photos:asset:00000000-0000-7000-8000-000000000001",
      type: "photos/asset",
      title: "Strand.jpg",
    },
    has_password: true,
    created_at: "2026-12-01T10:00:00Z",
    expires_at: "2026-12-08T10:00:00Z",
  };
  const base = createTestContext({
    module: { id: "photos", version: "0.1.0" },
    route: "/",
  });
  const fetch = (): Promise<Response> =>
    Promise.resolve(Response.json({ items: [link], next_cursor: null }));
  const ctx = {
    ...base,
    session: { ...base.session, locale: "de" },
    api: { ...base.api, fetch },
  };
  render(SharedLinks, {
    props: { ctx, signal: ctx.signal },
    context: new Map([[PHOTOS_TEXTS, de]]),
  });

  const meta = await screen.findByText(/Gültig bis/);
  const button = screen.getByRole("button", {
    name: "Link beenden: Strand.jpg",
  });

  // Wide enough that no word or date parts in the middle.
  expect(
    meta.parentElement?.getBoundingClientRect().width,
  ).toBeGreaterThanOrEqual(180);
  expect(button.getBoundingClientRect().right).toBeLessThanOrEqual(320);
});
