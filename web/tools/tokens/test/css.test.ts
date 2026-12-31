import { globSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { renderTokensCss, renderTypographyCss } from "../src/css.ts";
import { formatValue } from "../src/format.ts";
import { sources } from "./sources.ts";

const root = join(import.meta.dirname, "../../../..");

/** The declarations of the first rule whose selector is exactly `selector`. */
function block(css: string, selector: string): string {
  const start = css.indexOf(`${selector} {`);
  expect(start, `no rule for ${selector}`).toBeGreaterThanOrEqual(0);
  return css.slice(start, css.indexOf("}", start));
}

describe("tokens.css", () => {
  const css = renderTokensCss(sources());

  it("names_match_design_system", () => {
    const light = block(css, ':root,\n[data-theme="light"]');
    expect(light).toContain("--surface-raised: #ffffff;");
    expect(light).toContain("--space-4: 16px;");
    expect(light).toContain("--radius-md: 10px;");
    expect(light).toContain("--titlebar: 40px;");
    expect(light).toContain("--duration-fast: 120ms;");
    expect(light).toContain("--easing-standard: cubic-bezier(0.2, 0, 0, 1);");
    expect(light).toContain("--layer-modal: 3000;");
    expect(light).toContain("--opacity-disabled: 0.45;");
    expect(light).toContain(
      '--font-sans: "Atkinson Hyperlegible Next", ui-sans-serif, system-ui, sans-serif;',
    );
    expect(light).toContain("--edge: rgb(38 33 28 / 0.122);");
    expect(light).toContain(
      "--focus-ring: 0 0 0 2px var(--surface), 0 0 0 4px var(--focus);",
    );
    expect(light).toMatch(/--shadow-window: 0 \d+px/);
    expect(light).not.toContain("--shadow-focus-ring");
    expect(block(css, '[data-theme="dark"]')).toContain("--accent: #72c6b8;");
  });

  it("dark_query_skipped_when_light_forced", () => {
    expect(css).toContain(
      '@media (prefers-color-scheme: dark) {\n  :root:not([data-theme="light"]) {\n    --desktop: #141210;',
    );
  });

  it("controls_of_the_browser_follow_the_theme", () => {
    // Without it the picker icon of a date field stays black on a dark surface.
    expect(block(css, ':root,\n[data-theme="light"]')).toContain(
      "color-scheme: light;",
    );
    expect(block(css, '[data-theme="dark"]')).toContain("color-scheme: dark;");
    expect(block(css, ':root:not([data-theme="light"])')).toContain(
      "color-scheme: dark;",
    );
  });

  it("contrast_more_selector_present", () => {
    const more = renderTokensCss(
      sources({
        color: { $type: "color", "ink-muted": { $value: "{color.ink}" } },
      }),
    );
    // Nested themed subtrees declare their own values, so they get the overrides too.
    expect(
      block(
        more,
        ':root[data-contrast="more"],\n:root[data-contrast="more"] [data-theme]',
      ),
    ).toContain("--ink-muted: var(--ink);");
    expect(more).toContain(
      '@media (prefers-contrast: more) {\n  :root:not([data-contrast="normal"]),\n  :root:not([data-contrast="normal"]) [data-theme] {\n    --ink-muted: var(--ink);',
    );
    // Same specificity as the system-dark rule, and later, so the override wins there too.
    expect(more.indexOf("prefers-contrast")).toBeGreaterThan(
      more.indexOf("prefers-color-scheme"),
    );
  });

  it("aliasing_tokens_redeclared_per_theme", () => {
    // A var() inside a custom property resolves where it is declared, so a nested
    // [data-theme="dark"] needs its own --focus-ring to pick up the dark --surface.
    expect(block(css, '[data-theme="dark"]')).toContain(
      "--focus-ring: 0 0 0 2px var(--surface), 0 0 0 4px var(--focus);",
    );
  });

  it("refuses_colour_without_srgb_hex", () => {
    expect(() =>
      formatValue({ colorSpace: "srgb", components: [0.1, 0.4, 0.38] }, String),
    ).toThrow(/hex/);
    expect(() =>
      formatValue(
        { colorSpace: "display-p3", components: [1, 0, 0], hex: "#ff0000" },
        String,
      ),
    ).toThrow(/srgb/);
  });

  it("refuses_two_tokens_with_one_css_name", () => {
    const clash = sources();
    const base = {
      ...clash.base,
      size: {
        $type: "dimension",
        desktop: { $value: { value: 1, unit: "px" } },
      },
    };
    expect(() => renderTokensCss({ ...clash, base })).toThrow(/--desktop/);
  });

  it("typography_shorthands_reach_shadow_roots", () => {
    // Classes do not cross shadow boundaries; custom properties inherit into them.
    const light = block(css, ':root,\n[data-theme="light"]');
    expect(light).toContain(
      "--type-label: 550 calc(14px * var(--text-scale, 1))/1.4286 var(--font-sans);",
    );
    expect(light).toContain(
      "--type-code: 450 calc(13px * var(--text-scale, 1))/1.5385 var(--font-mono);",
    );
    // A field never gets the small text that makes an iPhone zoom in.
    expect(light).toContain(
      "--type-body-touch: 400 calc(16px * max(1, var(--text-scale, 1)))/1.5 var(--font-sans);",
    );
    // `font` has no letter-spacing slot.
    expect(light).toContain("--type-title-tracking: -0.22px;");
  });

  it("quotes_every_named_font_family", () => {
    expect(
      formatValue(["Default", "1Password", "system-ui", "sans-serif"], String),
    ).toBe('"Default", "1Password", system-ui, sans-serif');
  });
});

describe("typography.css", () => {
  it("typography_classes_generated", () => {
    const css = renderTypographyCss(sources());
    expect(block(css, ".type-body")).toContain(
      "font-family: var(--font-sans);",
    );
    expect(block(css, ".type-body")).toContain(
      "font-size: calc(15px * var(--text-scale, 1));",
    );
    expect(block(css, ".type-body")).toContain("line-height: 1.4667;");
    expect(block(css, ".type-code")).toContain(
      "font-family: var(--font-mono);",
    );
    for (const name of [
      "display",
      "title",
      "heading",
      "body-touch",
      "body-strong",
      "label",
      "meta",
    ]) {
      expect(css).toContain(`.type-${name} {`);
    }
  });

  it("every_type_class_in_the_web_sources_has_a_rule", () => {
    const css = renderTypographyCss(sources());
    const used = new Set<string>();
    for (const file of globSync(
      ["web/*/src/**/*.svelte", "server/crates/*/web/src/**/*.svelte"],
      { cwd: root },
    )) {
      const source = readFileSync(join(root, file), "utf8");
      for (const [, classes] of source.matchAll(/class="([^"]*)"/g))
        for (const name of classes?.split(/\s+/) ?? [])
          if (name.startsWith("type-")) used.add(name);
    }

    expect(used.size).toBeGreaterThan(0);
    expect([...used].filter((name) => !css.includes(`.${name} {`))).toEqual([]);
  });

  it.each(["web/shell/src/main.ts", "web/shell/src/share/main.ts"])(
    "%s_links_the_classes_that_module_hosts_copy",
    (entry) => {
      expect(readFileSync(join(root, entry), "utf8")).toContain(
        'import "@stube/tokens/typography.css";',
      );
    },
  );
});

describe("fonts.css", () => {
  it("font_face_per_subset", async () => {
    const { loadFontLock, renderFontsCss } = await import("../src/fonts.ts");
    const css = renderFontsCss(loadFontLock());
    expect(css.match(/@font-face \{/g)).toHaveLength(3);
    expect(css).toContain("from web/packages/tokens/fonts/fonts.lock.json");
    expect(css).toContain('font-family: "Atkinson Hyperlegible Next";');
    expect(css).toContain(
      'src: url("../fonts/atkinson-hyperlegible-next-latin-ext.woff2") format("woff2");',
    );
    expect(css).toContain("font-display: swap;");
    expect(css).toContain("font-weight: 200 800;");
    expect(css).toMatch(/unicode-range: U\+0000-00FF, /);
  });
});
