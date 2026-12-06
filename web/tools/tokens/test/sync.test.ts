import { describe, expect, it } from "vitest";
import { handwrittenErrors, syncErrors } from "../src/sync.ts";
import { HANDOFF_FILE, readJson, type TokenGroup } from "../src/model.ts";
import { sources } from "./sources.ts";

const handoff = readJson(HANDOFF_FILE);

describe("sync", () => {
  it("committed_import_is_fresh", () => {
    expect(syncErrors(handoff, sources())).toEqual([]);
  });

  it("stale_import_names_first_differing_token", () => {
    const changed = structuredClone(handoff) as {
      color: { accent: { $value: { hex: string } } };
    };
    changed.color.accent.$value.hex = "#1b6b63";
    expect(syncErrors(changed as unknown as TokenGroup, sources())).toEqual([
      "design/tokens/semantic.light.tokens.json: color.accent differs from docs/design/tokens.json; run make tokens-import",
    ]);
  });

  it("shell_token_shadowing_handoff_fails", () => {
    const base = sources();
    const shell = {
      ...base.shell,
      color: { accent: { $value: "{color.accent-soft}" } },
    };
    expect(handwrittenErrors({ ...base, shell })).toContain(
      "design/tokens/shell.tokens.json: color.accent shadows a handoff token",
    );
  });

  it("handwritten_values_are_aliases_or_dimensions", () => {
    const base = sources();
    const shell = {
      ...base.shell,
      color: {
        "snap-preview": { $value: { colorSpace: "srgb", hex: "#123456" } },
      },
    };
    expect(handwrittenErrors({ ...base, shell })).toContain(
      "design/tokens/shell.tokens.json: color.snap-preview must alias a token or be a dimension",
    );
  });

  it("committed_handwritten_files_pass", () => {
    expect(handwrittenErrors(sources())).toEqual([]);
  });

  it("contrast_override_must_name_a_role", () => {
    const contrastMore = { color: { "ink-mutd": { $value: "{color.ink}" } } };
    expect(handwrittenErrors({ ...sources(), contrastMore })).toContain(
      "design/tokens/semantic.contrast-more.tokens.json: color.ink-mutd overrides no token",
    );
  });

  it("stale_type_names_the_token", () => {
    const changed = structuredClone(handoff) as {
      color: { edge: Record<string, unknown> };
    };
    changed.color.edge["$type"] = "shadow";
    expect(
      syncErrors(changed as unknown as TokenGroup, sources())[0],
    ).toContain(": color.edge differs");
  });
});
