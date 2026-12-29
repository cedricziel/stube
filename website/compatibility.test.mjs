import { test } from "node:test";
import assert from "node:assert/strict";
import { loadMatrix, render, check } from "./compatibility.mjs";

test("rejects unsubstantiated results and stale guides", () => {
  const data = loadMatrix();
  assert.throws(() => check("stale"), /stale/);
  const row = data.clients.find(c => c.app === "Finder");
  row.results[3] = "Verified";
  assert.throws(() => render(data), /evidence/);
  row.results[3] = "Maybe";
  assert.throws(() => render(data), /result/);
});

test("rejects wrong column counts and missing fixture tests", () => {
  const data = loadMatrix();
  const row = data.clients.find(c => c.app === "Finder");
  row.test = "missing.rs";
  assert.throws(() => render(data), /missing.rs/);
  row.results.pop();
  assert.throws(() => render(data), /seven/);
});

test("links versioned client evidence and rejects impossible dates", () => {
  const data = loadMatrix();
  const row = data.clients[0];
  row.results[2] = "Verified";
  row.evidence = { build: "abc", version: "2.0", os: "Linux", date: "2026-02-28", url: "https://example.org/run" };
  assert.match(render(data), /Stube abc, app 2.0, Linux, 2026-02-28\]\(https:\/\/example.org\/run\)/);
  row.evidence.date = "2026-02-30";
  assert.throws(() => render(data), /evidence/);
});
