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

test("flags rclone 1.60.1 partial writes and same-size copy skips", () => {
  const data = loadMatrix();
  const row = data.clients.find(c => c.app === "rclone");
  assert.equal(row.results[3], "Partial");
  const text = render(data);
  assert.match(text, /rclone warning:.*rclone 1\.60\.1 in generic WebDAV mode.*skip edits if file size stays the same/s);
  assert.match(text, /--ignore-times.*including unchanged files/);
  assert.match(text, /Do not rely on this command for backups/);
  assert.match(text, /Stube 671dc9458a1a66cacb3cd13bd7c40e3e56f78a13, app rclone 1\.60\.1\+dfsg-2\+b5 \(v1\.60\.1-DEV\), generic WebDAV vendor other, Debian 12\.15 amd64, 2026-12-31\]\(https:\/\/github\.com\/cedricziel\/stube\/issues\/2635#rclone-webdav-on-debian-12\)/);
});

test("records Thunderbird VTODO ratings, evidence, discovery warning and workaround", () => {
  const data = loadMatrix();
  const row = data.clients.find(c => c.app === "Thunderbird" && c.workflow === "CalDAV VTODO");
  assert.deepEqual(row.results, ["Verified", "Verified", "Verified", "Partial", "U", "U", "Verified"]);
  const text = render(data);
  assert.match(text, /Thunderbird warning:.*full `\/dav\/tasks\/` address.*workaround: complete weekly chores in Stube/is);
  assert.match(text, /Ticking a weekly chore in this Thunderbird version can make its due date and assignee disappear from Stube.*\[issue #3344\]\(https:\/\/github\.com\/cedricziel\/stube\/issues\/3344\)/s);
  assert.match(text, /Stube 671dc9458a1a66cacb3cd13bd7c40e3e56f78a13, app Thunderbird 153\.9\.0esr build 20261207181813, Debian 12\.15 amd64, 2026-12-31\]\(https:\/\/github\.com\/cedricziel\/stube\/issues\/2635#thunderbird-tasks-on-debian-12\)/);
});
