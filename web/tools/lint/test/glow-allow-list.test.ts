import { describe, expect, it } from "vitest";
import { lint } from "./lint.ts";

const RULE = "glow-allow-list";
const STYLE =
  "<style>\n  .mark {\n    background: var(--glow-soft);\n  }\n</style>\n";

describe(RULE, () => {
  it("flags_glow_outside_allow_list", () => {
    const messages = lint("web/shell/src/Window.svelte", STYLE, RULE);
    expect(messages).toHaveLength(1);
    expect(messages[0]).toMatchObject({ ruleId: `stube/${RULE}`, line: 3 });
    expect(messages[0]?.message).toContain("--glow-soft");
  });

  it("allows_glow_in_listed_file", () => {
    expect(
      lint("web/shell/src/mini-player/MiniPlayer.svelte", STYLE, RULE),
    ).toEqual([]);
  });
});
