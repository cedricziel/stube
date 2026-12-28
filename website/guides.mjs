// The guides on the website, in reading order. Paths are below docs/, which stays the source.
// A guide's front matter holds its `description`, its `slug` and, if the site should not use the
// first heading, its `title`.
// `omit` leaves out sections for contributors: test drills, protocol details, capture commands.
export const groups = [
  {
    title: "Run your server",
    guides: [
      { src: "operations/backup.md", omit: ["Check the report on a phone"] },
      { src: "sign-in-providers.md" },
      { src: "operations/account-recovery.md" },
      { src: "unused-file-cleanup.md" },
    ],
  },
  {
    title: "Everyday apps",
    guides: [
      { src: "general-modules.md", omit: ["Render the pictures again", "Publish iPhone app links for a self-built Hub", "Regenerate the sample renders"] },
      { src: "calendar/README.md", intro: false, omit: ["Try an import today", "Two-phone acceptance check", "Check a file before sharing", "Import and export", "CalDAV details", "Save one change and refresh", "Render the pictures again", "Check the same pickup in Hub"] },
      { src: "household-contacts.md", omit: ["Try it on two phones", "Check the result", "Compatibility limits"] },
      { src: "household-tasks.md", omit: ["Browser checks"] },
      { src: "settings/storage.md" },
    ],
  },
  {
    title: "Files",
    guides: [
      { src: "files-member-sharing.md" },
      { src: "file-requests.md" },
      { src: "files-search.md" },
      { src: "files-previews.md" },
      { src: "offline-directions.md" },
      { src: "general-links.md" },
      { src: "files-export.md" },
    ],
  },
  {
    title: "Photos",
    guides: [
      { src: "photos-getting-started.md", omit: ["Regenerate the sample renders"] },
      { src: "photos-online-library.md", omit: ["Reproduce the captures"] },
      { src: "photos-online-search.md", omit: ["Reproduce the captures"] },
      { src: "photos-import-library.md", omit: ["Make the capture again"] },
      { src: "photos-share-import.md", omit: ["Regenerate the sample renders"] },
    ],
  },
];
