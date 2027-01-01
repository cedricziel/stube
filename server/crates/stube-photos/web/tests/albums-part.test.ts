import { screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import { open } from "./albums-helpers.ts";

vi.mock("../src/Albums.svelte", () => {
  throw new Error("the part did not come");
});

describe("The Albums screen as a part of its own", () => {
  it("leaves_the_timeline_working_when_it_cannot_be_fetched", async () => {
    open("/");

    expect(await screen.findByRole("option")).toBeTruthy();
  });

  it("says_so_on_the_albums_route", async () => {
    open("/albums");

    expect((await screen.findByRole("alert")).textContent).toContain(
      "This part could not be loaded.",
    );
  });
});
