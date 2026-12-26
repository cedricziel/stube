import { mkdtempSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { buildShell } from "./build.ts";

const specifiersFile = join(
  mkdtempSync(join(tmpdir(), "stube-specifiers-")),
  "shared-specifiers.json",
);

describe("the typeface", () => {
  it("is_declared_shipped_and_preloaded_by_the_shell", async () => {
    const shell = await buildShell({ specifiersFile });
    const assets = readdirSync(join(shell.dir, "assets"));
    const font = assets.find((file) =>
      /^atkinson-hyperlegible-next-latin-(?!ext)[\w-]+\.woff2$/.test(file),
    );
    expect(font, assets.join()).toBeDefined();

    const css = assets
      .filter((file) => file.endsWith(".css"))
      .map((file) => shell.read(`assets/${file}`))
      .join("");
    expect(css).toMatch(
      /@font-face\{[^}]*font-family:["']?Atkinson Hyperlegible Next/,
    );

    // The preload names the very file the style sheet asks for, so it is fetched once.
    expect(shell.read("index.html")).toMatch(
      new RegExp(
        `<link\\s+rel="preload"\\s+href="/assets/${font ?? ""}"\\s+as="font"\\s+type="font/woff2"\\s+crossorigin`,
      ),
    );
    expect(css).toContain(font);
  }, 120_000);
});
