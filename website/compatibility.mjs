import { readFileSync, writeFileSync } from "node:fs";
import { parse } from "yaml";

const docs = new URL("../docs/", import.meta.url);
const guide = new URL("compatibility.md", docs);
const read = url => readFileSync(url, "utf8");
export const loadMatrix = () => parse(read(new URL("compatibility.yaml", docs)));
const repo = "https://github.com/cedricziel/stube";

function testLink(test) {
  if (typeof test !== "string") throw Error("Missing test reference");
  const [path, name] = test.split("#");
  if (!/^server\/[\w./-]+\.rs$/.test(path) || path.includes("..")) throw Error("Invalid test " + test);
  const lines = read(new URL("../" + path, docs)).split("\n");
  const line = name && lines.findIndex(l => l.includes("fn " + name + "(")) + 1;
  if (name && !line) throw Error("Missing test " + test);
  return `[Test](${repo}/blob/main/${path}${line ? "#L" + line : ""})`;
}

function table(head, rows) {
  if (!rows.length) throw Error("Empty matrix");
  const seen = new Set();
  return [head, head.map(() => "---"), ...rows].map(row => {
    const key = JSON.stringify(row.slice(0, 2));
    if (seen.has(key) || row.some(cell => typeof cell !== "string" || !cell.trim() || /[|<>\n]/.test(cell)))
      throw Error("Invalid or duplicate row " + key);
    seen.add(key);
    return "| " + row.join(" | ") + " |";
  }).join("\n");
}

function client({ app, workflow, results, test, evidence }) {
  if (!Array.isArray(results) || results.length !== 7) throw Error(app + " needs seven results");
  const links = [];
  if (results.includes("Fixture")) links.push(testLink(test));
  if (results.some(r => !["Fixture", "U", "—", "Verified", "Partial", "Failed"].includes(r)))
    throw Error("Invalid result for " + app);
  if (results.some(r => ["Verified", "Partial", "Failed"].includes(r))) {
    const { build, version, os, date, url } = evidence ?? {};
    if (![build, version, os, date, url].every(v => typeof v === "string" && v.trim()) ||
        !/^https:\/\/[^\s()]+$/.test(url) || !/^\d{4}-\d{2}-\d{2}$/.test(date) ||
        !Number.isFinite(Date.parse(date)) || new Date(date).toISOString().slice(0, 10) !== date)
      throw Error("Missing or invalid evidence for " + app);
    links.push(`[Stube ${build}, app ${version}, ${os}, ${date}](${url})`);
  }
  return [app, workflow, ...results, links.join(", ") || "—"];
}

export function render({ clients, standards }) {
  return `<!-- Generated from docs/compatibility.yaml with npm run compatibility in website. -->

# Compatibility

Check your app or explore the [roadmap](roadmap.md).

## Apps and devices

**U** means unverified. **Fixture** marks a request replay in a server test. **—** means outside this workflow. DAV delta sync uses RFC 6578.

> **rclone warning:** With rclone 1.60.1 in generic WebDAV mode, plain \`rclone copy\` can report success and skip edits if file size stays the same. \`--ignore-times\` transfers every file again, including unchanged files. Do not rely on this command for backups.

> **Thunderbird tasks:** Enter the full \`/dav/tasks/\` address; finding it from the server name alone is untested. In a Stube build without [#3362](${repo}/pull/3362), changing or ticking off one week of a weekly chore in Thunderbird can make it lose its due date and assignee. Complete weekly chores in Stube until you update.

${table(["App", "Workflow", "Discover", "Sign in", "Read", "Write", "Delta sync", "Conflicts", "Revoke", "Evidence"], clients.map(client))}

## Standards and integrations

Implemented covers only the operation listed. Planned work is tracked in [issue #2635](${repo}/issues/2635).

${table(["Protocol or format", "Operation", "Status", "Evidence"], standards.map(({name, scope, status, test}) => {
    if (!["Implemented", "Planned"].includes(status)) throw Error("Invalid status for " + name);
    return [name, scope, status, status === "Implemented" ? testLink(test) : "—"];
  }))}
`;
}

export function check(text = read(guide)) {
  if (text !== render(loadMatrix())) throw Error("Compatibility guide is stale. Run npm run compatibility in website.");
}

if (import.meta.main) writeFileSync(guide, render(loadMatrix()));
