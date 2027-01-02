// The guides on the website, in reading order. Paths are below docs/, which stays the source.
// A guide's front matter holds its `description`, its `slug` and, if the site should not use the
// first heading, its `title`. Text between `<!-- contributors -->` and `<!-- /contributors -->`
// stays off the site: test drills, protocol details, capture commands. A group with a `lang` holds
// guides in that language.
export const groups = [
  {
    title: "Get started",
    guides: [
      "roadmap.md",
      "invite-someone.md",
      "join-a-household.md",
      "app-permissions.md",
      "delete-a-household.md",
    ],
  },
  {
    title: "Auf Deutsch",
    lang: "de",
    guides: [
      "de/invite-someone.md",
      "de/join-a-household.md",
      "de/app-permissions.md",
      "de/first-backup.md",
      "de/connect-a-phone.md",
    ],
  },
  {
    title: "Run your server",
    guides: [
      "operations/backup.md",
      "operations/storage.md",
      "operations/late-updates.md",
      "sign-in-providers.md",
      "operations/account-recovery.md",
      "operations/deleted-household.md",
      "unused-file-cleanup.md",
      "build-a-module.md",
    ],
  },
  {
    title: "Everyday apps",
    guides: [
      "general-modules.md",
      "calendar/README.md",
      "calendar-import.md",
      "household-contacts.md",
      "household-tasks.md",
      "tables.md",
      "workflows.md",
      "settings/storage.md",
    ],
  },
  {
    title: "Files",
    guides: [
      "notes.md",
      "notes-in-and-out.md",
      "files-member-sharing.md",
      "file-requests.md",
      "files-search.md",
      "files-app-and-finder.md",
      "paper-letters.md",
      "files-previews.md",
      "files-mounts.md",
      "offline-directions.md",
      "general-links.md",
      "files-export.md",
    ],
  },
  {
    title: "Photos",
    guides: [
      "photos-getting-started.md",
      "photos-online-library.md",
      "photos-online-search.md",
      "operations/photo-worker.md",
      "photos-import-library.md",
      "photos-share-import.md",
    ],
  },
];
