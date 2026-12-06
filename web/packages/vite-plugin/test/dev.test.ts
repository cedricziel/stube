import { createServer as createHttpServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { afterEach, describe, expect, it } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { stube } from "../src/index.ts";
import { FIXTURES } from "./build.ts";

const listening = async (server: Server): Promise<string> => {
  await new Promise<void>((done) => server.listen(0, "127.0.0.1", done));
  return `http://127.0.0.1:${String((server.address() as AddressInfo).port)}`;
};

describe("dev server", () => {
  const closers: (() => Promise<void>)[] = [];
  afterEach(async () => {
    for (const close of closers.splice(0)) await close();
  });

  it("proxies_api_bff_and_ui", async () => {
    const upstream = createHttpServer((req, res) => {
      res.setHeader("content-type", "text/plain");
      res.end(`stube ${req.method ?? ""} ${req.url ?? ""}`);
    });
    const target = await listening(upstream);
    closers.push(
      () =>
        new Promise((done) => {
          upstream.close(() => {
            done();
          });
        }),
    );

    const vite: ViteDevServer = await createServer({
      root: `${FIXTURES}shared-module`,
      configFile: false,
      logLevel: "silent",
      server: { port: 0, host: "127.0.0.1" },
      plugins: [stube({ id: "files", devServer: target })],
    });
    await vite.listen();
    closers.push(() => vite.close());
    const origin = vite.resolvedUrls?.local[0]?.replace(/\/$/, "") ?? "";

    for (const path of [
      "/api/v1/ui/manifest",
      "/bff/session",
      "/ui/modules/files/x.js",
    ]) {
      const res = await fetch(`${origin}${path}`);
      expect(await res.text()).toBe(`stube GET ${path}`);
    }
    const own = await fetch(`${origin}/uikit/button.js`);
    expect(await own.text()).not.toMatch(/^stube /);
    const source = await fetch(`${origin}/src/index.ts`);
    expect(await source.text()).not.toMatch(/^stube /);
  });
});
