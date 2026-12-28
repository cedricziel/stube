/** Which `--app-*` token an app's tile takes. */
const OWN = {
  files: "files",
  photos: "photos",
  music: "music",
  tasks: "tasks",
  calendar: "calendar",
  contacts: "contacts",
  notes: "notes",
  search: "search",
  settings: "settings",
  admin: "settings",
} as const;

export type AppColour = (typeof OWN)[keyof typeof OWN];

const SPARE: readonly AppColour[] = [
  "files",
  "photos",
  "music",
  "search",
  "tasks",
];

/** An app the shell does not know keeps one of the colours, the same one every time. */
export function appColour(app: string): AppColour {
  const name = app.replace(/^system:/, "");
  if (Object.hasOwn(OWN, name)) return OWN[name as keyof typeof OWN];
  let sum = 0;
  for (const char of name) sum += char.codePointAt(0) ?? 0;
  return SPARE[sum % SPARE.length] ?? "search";
}
