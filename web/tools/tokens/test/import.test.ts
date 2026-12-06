import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { splitHandoff, type TokenGroup } from "../src/import.ts";
import { loadSources } from "../src/model.ts";

const handoff = JSON.parse(
  readFileSync(
    new URL("../../../../docs/design/tokens.json", import.meta.url),
    "utf8",
  ),
) as TokenGroup;
const { base, light, dark } = splitHandoff(handoff);

/** Returns the node at a dotted token path, or undefined. */
function at(group: TokenGroup, path: string): unknown {
  let node: unknown = group;
  for (const key of path.split(".")) {
    node = (node as Record<string, unknown> | undefined)?.[key];
  }
  return node;
}

describe("splitHandoff", () => {
  it("day_value_goes_to_light", () => {
    expect(at(light, "color.accent.$value")).toMatchObject({ hex: "#1b6b62" });
    expect(at(light, "color.accent.$description")).toBe(
      at(handoff, "color.accent.$description"),
    );
    expect(at(light, "color.$type")).toBe("color");
    expect(at(light, "color.accent.$extensions")).toBeUndefined();
  });

  it("evening_value_goes_to_dark", () => {
    expect(at(dark, "color.accent.$value")).toMatchObject({ hex: "#72c6b8" });
    const modes = at(handoff, "shadow.window.$extensions") as Record<
      string,
      { dark: unknown }
    >;
    expect(at(dark, "shadow.window.$value")).toEqual(
      modes["dev.stube.modes"]?.dark,
    );
  });

  it("token_without_dark_value_goes_to_base", () => {
    expect(at(base, "space.4.$value")).toEqual({ value: 16, unit: "px" });
    expect(at(base, "space.$type")).toBe("dimension");
    expect(at(base, "color.on-media.$value")).toMatchObject({ hex: "#f2ece4" });
    expect(at(light, "space")).toBeUndefined();
    expect(at(light, "color.on-media")).toBeUndefined();
    expect(at(base, "color.accent")).toBeUndefined();
  });

  it("focus_ring_aliases_stay_aliases", () => {
    const ring = at(base, "shadow.focus-ring.$value") as { color: unknown }[];
    expect(ring.map((layer) => layer.color)).toEqual([
      "{color.surface}",
      "{color.focus}",
    ]);
  });

  it("translucent_edge_keeps_alpha", () => {
    expect(at(light, "color.edge.$value")).toMatchObject({
      hex: "#26211c",
      alpha: 0.122,
    });
    expect(at(dark, "color.edge.$value")).toMatchObject({
      hex: "#ffffff",
      alpha: 0.102,
    });
  });
});

it("missing_build_source_fails", () => {
  expect(() => loadSources("/nonexistent")).toThrow(/base\.tokens\.json/);
});
