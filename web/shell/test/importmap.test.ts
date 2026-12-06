import { mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { generateSharedSpecifiers } from "@stube/vite-plugin";
import { beforeAll, describe, expect, it } from "vitest";
import { buildShell, type BuiltShell } from "./build.ts";

interface ImportMap {
  imports: Record<string, string>;
}

const specifiersFile = join(
  mkdtempSync(join(tmpdir(), "stube-specifiers-")),
  "shared-specifiers.json",
);
const expected = generateSharedSpecifiers();
let shell: BuiltShell;

beforeAll(async () => {
  shell = await buildShell({ specifiersFile });
}, 120_000);

describe("import map", () => {
  it("maps_every_svelte_export", () => {
    const map = JSON.parse(shell.read("importmap.json")) as ImportMap;
    expect(Object.keys(map.imports).sort()).toEqual(expected.specifiers);
    for (const url of Object.values(map.imports)) {
      expect(url).toMatch(/^\/assets\/rt\/[\w-]+-[\w-]{8}\.js$/);
      expect(shell.runtimeFiles).toContain(url.slice("/assets/rt/".length));
    }
    const html = shell.read("index.html");
    const inline = /<script type="importmap">(.*?)<\/script>/s.exec(html);
    expect(inline?.[1] && JSON.parse(inline[1])).toEqual(map);
    expect(html.indexOf('type="importmap"')).toBeLessThan(
      html.indexOf('type="module"'),
    );
  });

  it("writes_shared_specifiers_with_svelte_version", () => {
    const written = JSON.parse(readFileSync(specifiersFile, "utf8")) as {
      svelte: string;
      specifiers: string[];
    };
    expect(written).toEqual(expected);
    expect(written.svelte).toMatch(/^5\.\d+\.\d+$/);
  });

  it("records_runtime_svelte_version_in_the_build", () => {
    expect(JSON.parse(shell.read("stube-shell.json"))).toEqual({
      svelte: expected.svelte,
    });
  });
});
