import { describe, expect, it } from "vitest";
import { Toasts } from "../src/context/toasts.ts";
import { Windows } from "../src/context/windows.ts";
import { places } from "../src/desktop/places.ts";
import { filesFixture } from "./fixtures.ts";

function storage(): Pick<Storage, "getItem" | "setItem"> {
  const items = new Map<string, string>();
  return {
    getItem: (key) => items.get(key) ?? null,
    setItem: (key, value) => void items.set(key, value),
  };
}

const desktop = (kept: ReturnType<typeof places>) => {
  let n = 0;
  return new Windows({
    area: { width: 1440, height: 836 },
    newId: () => `w_${String(++n)}`,
    toasts: new Toasts(),
    places: kept,
  });
};

const rectOf = (windows: Windows, id: string | null) =>
  windows.desktop.windows.find((w) => w.id === id)?.rect;

describe("where an app's window was", () => {
  it("comes_back_after_closing_and_a_reload", async () => {
    const device = storage();
    const first = desktop(places(device, "account-a"));
    const id = first.open(filesFixture()) ?? "";
    first.update((d) => ({
      ...d,
      windows: d.windows.map((w) => ({
        ...w,
        rect: { x: 40, y: 50, width: 700, height: 500 },
      })),
    }));
    await first.close(id);

    const later = desktop(places(device, "account-a"));
    expect(rectOf(later, later.open(filesFixture()))).toEqual({
      x: 40,
      y: 50,
      width: 700,
      height: 500,
    });
    const other = desktop(places(device, "account-b"));
    expect(rectOf(other, other.open(filesFixture()))?.width).toBe(1050);
  });

  it("is_ignored_when_storage_holds_nonsense_or_refuses", () => {
    const broken = places(
      {
        getItem: () => "{",
        setItem: () => {
          throw new Error("full");
        },
      },
      "a",
    );
    expect(broken.get("files")).toBeUndefined();
    expect(() => {
      broken.set("files", { x: 0, y: 0, width: 1, height: 1 });
    }).not.toThrow();
  });
});
