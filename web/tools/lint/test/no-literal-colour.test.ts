import { describe, expect, it } from "vitest";
import { lint } from "./lint.ts";

const RULE = "no-literal-colour";

describe(RULE, () => {
  it("flags_hex_colour_in_style", () => {
    const messages = lint(
      "web/shell/src/Window.svelte",
      "<div></div>\n<style>\n  div {\n    color: #1b6b62;\n  }\n</style>\n",
      RULE,
    );
    expect(messages).toHaveLength(1);
    expect(messages[0]).toMatchObject({
      ruleId: `stube/${RULE}`,
      line: 4,
      column: 12,
    });
    expect(messages[0]?.message).toContain("#1b6b62");
  });

  it("flags_colour_functions_and_names", () => {
    const messages = lint(
      "web/shell/src/Window.svelte",
      "<style>\n  a { background: oklch(70% 0.1 200); border-color: red; }\n</style>\n",
      RULE,
    );
    expect(messages.map((m) => m.message)).toEqual([
      expect.stringContaining("oklch("),
      expect.stringContaining("red"),
    ]);
  });

  it("flags_literal_in_style_attribute", () => {
    const messages = lint(
      "web/shell/src/A.svelte",
      '<div style="color: #fff"></div>\n',
      RULE,
    );
    expect(messages).toHaveLength(1);
  });

  it("flags_literal_in_css_file", () => {
    const messages = lint(
      "web/packages/ui/src/a.css",
      "a {\n  color: rgb(0 0 0);\n}\n",
      RULE,
    );
    expect(messages).toMatchObject([{ line: 2, column: 10 }]);
  });

  it("allows_tokens_and_keywords", () => {
    const messages = lint(
      "web/shell/src/Window.svelte",
      "<style>\n  a:hover { color: var(--ink); background: transparent; fill: currentColor; white-space: nowrap; }\n</style>\n",
      RULE,
    );
    expect(messages).toEqual([]);
  });

  it("ignores_colours_in_comments", () => {
    const messages = lint(
      "web/shell/src/A.svelte",
      "<style>\n  a { color: var(--ink) /* was #fff, then red */; }\n</style>\n",
      RULE,
    );
    expect(messages).toEqual([]);
  });

  it("ignores_names_that_are_not_colours", () => {
    const messages = lint(
      "web/shell/src/A.svelte",
      '<style>\n  a { animation: blue-pulse 1s; grid-area: navy; font-family: "Inter", Tan, sans-serif; }\n</style>\n',
      RULE,
    );
    expect(messages).toEqual([]);
  });

  it("flags_literal_in_style_directive", () => {
    const messages = lint(
      "web/shell/src/A.svelte",
      '<div style:color="#fff"></div>\n',
      RULE,
    );
    expect(messages).toMatchObject([{ line: 1, column: 19 }]);
  });
});
