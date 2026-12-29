import { describe, expect, it } from "vitest";
import { lint } from "./lint.ts";

const RULE = "no-literal-text";
const FILE = "web/shell/src/dock/Dock.svelte";
const found = (code: string, file = FILE) =>
  lint(file, code, RULE).map((m) => m.message);

describe(RULE, () => {
  it("flags_text_between_tags", () => {
    expect(found("<p>\n  Nothing new.\n</p>\n")).toEqual([
      expect.stringContaining("Nothing new."),
    ]);
  });

  it("flags_text_a_component_shows_from_an_attribute", () => {
    expect(
      found('<Button label="Close" />\n<nav aria-label="Dock"></nav>\n'),
    ).toHaveLength(2);
    expect(found('<Menu label="{name} windows" />\n')).toHaveLength(1);
  });

  it("flags_text_inside_an_expression", () => {
    expect(found('<p>{ok ? "Saved" : text}</p>\n')).toHaveLength(1);
    expect(found("<p>{`${n} windows`}</p>\n")).toHaveLength(1);
    expect(found('<Field error={bad && "Not saved"} />\n')).toHaveLength(1);
  });

  it("flags_a_label_in_the_script", () => {
    expect(
      found(
        '<script>\n  const item = { id: "x", label: "Close" };\n</script>\n',
      ),
    ).toHaveLength(1);
    expect(
      found('toasts.show("Stube was updated.");\n', "web/shell/src/a.ts"),
    ).toHaveLength(1);
  });

  it("flags_the_default_of_a_label", () => {
    expect(
      found('<script>\n  let { label = "Loading" } = $props();\n</script>\n'),
    ).toHaveLength(1);
  });

  it("allows_values_that_nobody_reads", () => {
    expect(
      found(
        '<script>\n  import a from "./a.ts";\n  const x = { kind: "error", label: t.close };\n</script>\n' +
          '<kbd>Enter</kbd>\n<p class="note" role={on ? "alert" : "status"}>{t.nothing} · {n}%</p>\n',
      ),
    ).toEqual([]);
  });

  it("applies_only_to_translated_packages", () => {
    const code = "<p>Nothing new.</p>\n";
    expect(found(code, "web/system/src/settings/A.svelte")).toHaveLength(1);
    expect(found(code, "web/system/src/admin/A.svelte")).toHaveLength(1);
    expect(found(code, "web/packages/sdk/src/A.svelte")).toEqual([]);
    expect(found(code, "web/shell/src/share/View.svelte")).toEqual([]);
  });
});
