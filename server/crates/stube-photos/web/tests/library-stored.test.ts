import { blake3Hex } from "@stube/upload";
import { expect, it } from "vitest";
import { xmpBeside } from "../src/library-destination.ts";
import { type Asking, findCopies } from "../src/library-stored.ts";
import { libraryServer } from "./library-server.ts";

const hash = (text: string): Promise<string> => blake3Hex(new Blob([text]));
const asking = (server: ReturnType<typeof libraryServer>): Asking => ({
  api: server.api,
  signal: new AbortController().signal,
  persist: (ask) => ask(),
  each: async (all, work) => {
    for (const one of all) await work(one);
  },
  onAsked: () => undefined,
});

it("copies_are_found_with_what_lies_beside_them", async () => {
  const server = libraryServer();
  await server.put("Phone/a.jpg", "A");
  await server.put("Phone/A.XMP", "x");
  await server.put("Phone/b.jpg", "B");
  await server.put("Shared/c.jpg", "C");
  await server.put("Phone/live.heic", "still");
  server.state.shared.add(server.nodes.find((n) => n.name === "Shared")?.id ?? "");
  const [a, b, c, still, clip] = await Promise.all(["A", "B", "C", "still", "clip"].map(hash));
  const assets = new Map([a, b, c, still].map((one) => [one ?? "", server.state.library.get(one ?? "") ?? ""]));
  // The lookup answers the photo for the video of a Live Photo.
  assets.set(clip ?? "", server.state.library.get(still ?? "") ?? "").set("deleted", "asset-gone");

  const copies = await findCopies(asking(server), assets);

  const beside = (of = ""): unknown => {
    const copy = copies.get(of);
    return typeof copy === "object" ? [copy.name, xmpBeside(copy.folder, copy.name) !== undefined] : copy;
  };
  expect([a, b, c, still, clip, "deleted"].map(beside)).toEqual([
    ["a.jpg", true],
    ["b.jpg", false],
    "seen",
    ["live.heic", false],
    "clip",
    "gone",
  ]);
  const listings = server.state.calls.filter((call) => call.route.endsWith("/children"));
  expect(listings).toHaveLength(1);
  expect(server.state.calls.some((call) => call.route.startsWith("POST /api/files/v1/f"))).toBe(false);
});
