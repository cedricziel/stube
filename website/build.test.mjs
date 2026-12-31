import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const built = (path) => readFileSync(new URL(`_site/${path}`, import.meta.url), "utf8");

test("a German page marks the English groups of its sidebar as English", () => {
  execFileSync(process.execPath, ["build.mjs"], { cwd: new URL(".", import.meta.url) });
  const sidebar = built("docs/beitreten/index.html").match(/<nav class="sidebar"[^]*?<\/nav>/)[0];
  const languages = [...sidebar.matchAll(/<section( lang="(\w+)")?>/g)].map((section) => section[2]);
  assert.ok(languages.includes("de"));
  assert.ok(languages.every(Boolean), `unmarked sections: ${languages}`);
  assert.doesNotMatch(built("docs/photos/index.html"), /<section lang="en">/);
});

test("each German setup guide and its English one link to each other", () => {
  execFileSync(process.execPath, ["build.mjs"], { cwd: new URL(".", import.meta.url) });
  const body = (slug) => built(`docs/${slug}/index.html`).match(/<main[^]*?<\/main>/)[0];
  for (const [german, english] of [["einladen", "invite"], ["handy-verbinden", "calendar"]]) {
    assert.match(body(german), new RegExp(`href="\\.\\./${english}/`));
    assert.match(body(english), new RegExp(`href="\\.\\./${german}/`));
  }
});
