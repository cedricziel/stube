import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, it } from "vitest";
import { cssProperties } from "../src/css.ts";
import { renderTokensTs } from "../src/ts.ts";
import { sources } from "./sources.ts";

it("exports_every_role_per_theme", async () => {
  const file = join(mkdtempSync(join(tmpdir(), "stube-tokens-")), "tokens.ts");
  writeFileSync(file, renderTokensTs(sources()));
  const { tokens } = (await import(file)) as {
    tokens: Record<"light" | "dark", Record<string, string>>;
  };
  const roles = [...cssProperties(sources(), "light").keys()].map((p) =>
    p.slice(2),
  );
  expect(roles).toContain("surface-raised");
  for (const theme of ["light", "dark"] as const) {
    expect(Object.keys(tokens[theme]).sort()).toEqual([...roles].sort());
  }
  expect(tokens.light["accent"]).toBe("#1b6b62");
  expect(tokens.dark["accent"]).toBe("#72c6b8");
  // Aliases are resolved to the theme's value.
  expect(tokens.dark["focus-ring"]).toContain("#1f1b18");
});
