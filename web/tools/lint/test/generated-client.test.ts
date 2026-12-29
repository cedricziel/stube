import { describe, expect, it } from "vitest";
import { lint } from "./lint.ts";

const RULE = "generated-client";
const FILE = "server/crates/stube-photos/web/src/albums.ts";
const found = (code: string, file = FILE) => lint(file, code, RULE).length;

describe(RULE, () => {
  it("flags_a_hand_written_api_path", () => {
    expect(found('api.fetch("/api/photos/v1/albums");\n')).toBe(1);
    expect(found("api.fetch(`/api/v1/objects/${id}`);\n")).toBe(1);
    expect(found("link(`${origin}/api/v1/me`);\n")).toBe(1);
  });

  it("flags_every_use_of_a_path_constant", () => {
    const base = 'const BASE = "/api/files/v1";\n';
    expect(found(base)).toBe(1);
    expect(found(`${base}get(\`\${BASE}/nodes\`);\nget(BASE);\n`)).toBe(3);
    expect(
      found('import { base } from "./api.ts";\nget(`${base}/${id}`);\n'),
    ).toBe(1);
  });

  it("allows_a_type_called_base", () => {
    const uses = "export const of = (base: Base): Base => base;\n";
    expect(found(`import type { Base } from "./save.ts";\n${uses}`)).toBe(0);
    expect(found(`import { type Base } from "./save.ts";\n${uses}`)).toBe(0);
  });

  it("flags_a_helper_that_takes_the_method_and_a_path", () => {
    expect(found('call(api, "GET", "/household");\n')).toBe(1);
    expect(found('call(api, "DELETE", path, { signal });\n')).toBe(1);
    expect(found('const read = call("GET");\nlog("GET", 3);\n')).toBe(0);
  });

  it("flags_paths_in_components", () => {
    expect(
      found(
        '<script>\n  void ctx.api.fetch("/api/v1/me");\n</script>\n<img src={`/api/photos/v1/assets/${id}`} alt="" />\n',
        "server/crates/stube-photos/web/src/Root.svelte",
      ),
    ).toBe(2);
  });

  it("allows_the_path_of_a_generated_operation", () => {
    expect(
      found(
        'await client.GET("/api/photos/v1/albums/{id}", { params });\nawait client.DELETE("/api/v1/me");\n',
      ),
    ).toBe(0);
  });

  it("flags_a_path_in_the_options_of_a_generated_operation", () => {
    expect(
      found('client.POST("/api/v1/a", { body: { url: "/api/v1/b" } });\n'),
    ).toBe(1);
  });

  it("allows_other_addresses", () => {
    expect(
      found('get("/bff/session");\nget("/api/openapi.json");\nget(base);\n'),
    ).toBe(0);
  });

  it("leaves_tests_alone", () => {
    const code = 'serve("/api/v1/me");\n';
    expect(found(code, "web/shell/test/api.test.ts")).toBe(0);
    expect(
      found(code, "server/crates/stube-photos/web/tests/albums.test.ts"),
    ).toBe(0);
  });
});
