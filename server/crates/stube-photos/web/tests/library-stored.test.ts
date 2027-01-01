import { blake3Hex } from "@stube/upload";
import { expect, it } from "vitest";
import { xmpBeside } from "../src/library-destination.ts";
import { type Asking, findCopies } from "../src/library-stored.ts";
import { libraryServer } from "./library-server.ts";
import { problem } from "./upload-fake.ts";

const hash = (text: string): Promise<string> => blake3Hex(new Blob([text]));
const videos = async (...texts: string[]): Promise<Set<string>> =>
  new Set(await Promise.all(texts.map(hash)));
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
  server.state.shared.add(
    server.nodes.find((n) => n.name === "Shared")?.id ?? "",
  );
  const [a, b, c, still, clip] = await Promise.all(
    ["A", "B", "C", "still", "clip"].map(hash),
  );
  const assets = new Map(
    [a, b, c, still].map((one) => [
      one ?? "",
      server.state.library.get(one ?? "") ?? "",
    ]),
  );
  // The lookup answers the photo for the video of a Live Photo.
  assets
    .set(clip ?? "", server.state.library.get(still ?? "") ?? "")
    .set("deleted", "asset-gone");

  const copies = await findCopies(asking(server), assets, await videos("clip"));

  const beside = (of = ""): unknown => {
    const copy = copies.get(of);
    return typeof copy === "object"
      ? [copy.name, xmpBeside(copy.folder, copy.name).length > 0]
      : copy;
  };
  expect([a, b, c, still, clip, "deleted"].map(beside)).toEqual([
    ["a.jpg", true],
    ["b.jpg", false],
    "seen",
    ["live.heic", false],
    "clip",
    "gone",
  ]);
  const listings = server.state.calls.filter((call) =>
    call.route.endsWith("/children"),
  );
  expect(listings).toHaveLength(1);
  expect(
    server.state.calls.some((call) =>
      call.route.startsWith("POST /api/files/v1/f"),
    ),
  ).toBe(false);
});

it("a_large_folder_is_listed_two_hundred_at_a_time", async () => {
  const server = libraryServer();
  for (let n = 0; n < 201; n += 1)
    await server.put(`Phone/${String(n)}.jpg`, String(n));
  const [last, asset] = [...server.state.library].at(-1) ?? ["", ""];
  const copies = await findCopies(
    asking(server),
    new Map([[last, asset]]),
    new Set(),
  );
  expect(copies.get(last)).toMatchObject({ name: "200.jpg" });
  expect(
    server.state.calls.filter((call) => call.route.endsWith("/children")),
  ).toHaveLength(2);
});

it("changed_content_is_not_called_a_live_photo", async () => {
  const server = libraryServer();
  await server.put("Phone/a.jpg", "new");
  await server.put("Phone/v.mp4", "new video");
  const [asset, video] = [...server.state.library.values()];
  const [old, clip] = await Promise.all(["old", "old video"].map(hash));
  const assets = new Map([
    [old ?? "", asset ?? ""],
    [clip ?? "", video ?? ""],
  ]);
  const copies = await findCopies(
    asking(server),
    assets,
    await videos("old video"),
  );
  expect([...copies.values()]).toEqual(["changed", "changed"]);
});

it.each(["/api/photos/v1/assets/", "/api/files/v1/nodes/stat", "/children"])(
  "one_that_keeps_failing_does_not_end_the_others (%s)",
  async (path) => {
    const server = libraryServer();
    await server.put("Phone/a.jpg", "A");
    await server.put("Other/b.jpg", "B");
    const [a, b] = await Promise.all(["A", "B"].map(hash));
    const [phone] = server.nodes;
    server.state.on = ({ route }) => {
      if (!route.includes(path)) return null;
      const about =
        path === "/children"
          ? `/${phone?.id.split(":").pop() ?? ""}/children`
          : path.endsWith("stat")
            ? ""
            : (a ?? "");
      return route.includes(about) ? problem(500) : null;
    };
    const copies = await findCopies(
      asking(server),
      server.state.library,
      new Set(),
    );
    expect(copies.get(a ?? "")).toBe("unanswered");
    // One request asks for a hundred places.
    if (!path.endsWith("stat"))
      expect(copies.get(b ?? "")).toMatchObject({ name: "b.jpg" });

    server.state.on = ({ route }) =>
      route.includes(path) ? new TypeError("offline") : null;
    await expect(
      findCopies(asking(server), server.state.library, new Set()),
    ).rejects.toThrow("offline");
    server.state.on = ({ route }) =>
      route.includes(path) ? problem(401) : null;
    await expect(
      findCopies(asking(server), server.state.library, new Set()),
    ).rejects.toThrow();
  },
);
