// The guides on the website, in reading order. `src` is below docs/, which stays the source.
// `omit` leaves out sections for contributors: test drills, protocol details, capture commands.
export const groups = [
  {
    title: "Run your server",
    guides: [
      { src: "operations/backup.md", slug: "set-up-and-back-up", title: "Set up Stube, back it up and restore it", summary: "Start with Compose, schedule backups and practise a restore.", omit: ["Check the report on a phone"] },
      { src: "sign-in-providers.md", slug: "sign-in-providers", summary: "Let people sign in with an account they already have." },
      { src: "operations/account-recovery.md", slug: "account-recovery", summary: "Make a recovery link for someone who is locked out." },
      { src: "unused-file-cleanup.md", slug: "clean-up-unused-files", summary: "Free disk space that nothing uses any more." },
    ],
  },
  {
    title: "Everyday apps",
    guides: [
      { src: "general-modules.md", slug: "hub", summary: "Members, files, music and photos in the Stube Hub app.", omit: ["Render the pictures again", "Publish iPhone app links for a self-built Hub", "Regenerate the sample renders"] },
      { src: "calendar/README.md", slug: "calendar", title: "Use the household calendar", summary: "See the month, change events and connect a phone.", intro: false, omit: ["Try an import today", "Two-phone acceptance check", "Check a file before sharing", "Import and export", "CalDAV details", "Save one change and refresh", "Render the pictures again", "Check the same pickup in Hub"] },
      { src: "household-contacts.md", slug: "contacts", summary: "Keep one address book and connect it to a phone.", omit: ["Try it on two phones", "Check the result", "Compatibility limits"] },
      { src: "household-tasks.md", slug: "tasks", summary: "Shopping lists and weekly chores.", omit: ["Browser checks"] },
      { src: "settings/storage.md", slug: "storage", summary: "Check your quota and find your way in Settings." },
    ],
  },
  {
    title: "Files",
    guides: [
      { src: "files-member-sharing.md", slug: "file-access", summary: "See, change and remove access." },
      { src: "file-requests.md", slug: "file-requests", summary: "Collect files without showing the folder." },
      { src: "files-search.md", slug: "search-pdfs", summary: "Search the text of PDFs and scanned pages." },
      { src: "files-previews.md", slug: "file-previews", summary: "Picture previews and reading notes." },
      { src: "offline-directions.md", slug: "offline-notes", summary: "Keep a note readable and editable without a connection." },
      { src: "general-links.md", slug: "file-links", summary: "Open a folder from Shortcuts or another app." },
      { src: "files-export.md", slug: "export", summary: "Copy your files out of Stube and check every one." },
    ],
  },
  {
    title: "Photos",
    guides: [
      { src: "photos-getting-started.md", slug: "photos", summary: "Connect the Photos app, share albums and set up backup.", omit: ["Regenerate the sample renders"] },
      { src: "photos-online-library.md", slug: "photo-library", summary: "Browse by date, play videos and send copies.", omit: ["Reproduce the captures"] },
      { src: "photos-online-search.md", slug: "photo-search", summary: "Find a photo by place, date, camera or description.", omit: ["Reproduce the captures"] },
      { src: "photos-import-library.md", slug: "import-photos", summary: "Bring in ZIP files from another photo service.", omit: ["Make the capture again"] },
      { src: "photos-share-import.md", slug: "share-to-photos", summary: "Send pictures to Stube from another app.", omit: ["Regenerate the sample renders"] },
    ],
  },
];
