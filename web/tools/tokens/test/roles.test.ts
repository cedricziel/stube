import { describe, expect, it } from "vitest";
import { roleErrors } from "../src/sync.ts";
import { sources } from "./sources.ts";

describe("roles", () => {
  it("committed_roles_resolve", () => {
    expect(roleErrors(sources())).toEqual([]);
  });

  it("fails_on_missing_dark_role", () => {
    const base = sources();
    const dark = base.dark as { color: Record<string, unknown> };
    const { glow: _, ...withoutGlow } = dark.color;
    expect(
      roleErrors({ ...base, dark: { ...dark, color: withoutGlow } }),
    ).toContain("dark: color.glow has a light value but no dark value");
  });

  it("fails_on_alias_to_missing_role", () => {
    const errors = roleErrors(
      sources({ color: { "ink-muted": { $value: "{color.ink-strong}" } } }),
    );
    expect(errors).toContain(
      "light more-contrast: color.ink-muted: {color.ink-strong} names no token",
    );
    expect(errors).toContain(
      "dark more-contrast: color.ink-muted: {color.ink-strong} names no token",
    );
  });

  it("fails_on_alias_cycle", () => {
    const errors = roleErrors(
      sources({
        color: {
          "ink-muted": { $value: "{color.line}" },
          line: { $value: "{color.ink-muted}" },
        },
      }),
    );
    expect(errors.join("\n")).toMatch(
      /alias cycle color\.ink-muted → color\.line → color\.ink-muted/,
    );
  });

  it("generated_css_has_shell_and_contrast_roles", async () => {
    const { renderTokensCss } = await import("../src/css.ts");
    const css = renderTokensCss(sources(undefined));
    expect(css).toContain("--snap-preview: var(--accent-soft);");
    expect(css).toContain("--touch-target: 44px;");
    expect(css).toMatch(
      /:root\[data-contrast="more"\],\n:root\[data-contrast="more"\] \[data-theme\] \{[^}]*--ink-muted: var\(--ink\);/,
    );
  });
});
