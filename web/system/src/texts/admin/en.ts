import { en as shared } from "../en.ts";

/** The texts of Admin in English, grouped by section. */
export const en = {
  /** Picks the names that the server sends in several languages. */
  language: "en",
  /** Said the same way in Settings. */
  common: shared.common,
  roles: shared.roles,
  admin: {
    label: "Admin",
    forbidden: "Only household owners and admins can use Admin",
    groups: {
      people: "Household",
      safe: "Backups and storage",
      setup: "Setup",
    },
    intros: {
      apps: "Choose which apps this household uses.",
      modules: "Apps that others built, from their releases on GitHub.",
      search: "Set how search reads text, or rebuild its index.",
      signIn: "How people sign in and join this household.",
      backups: "Copies of this server, to get everything back after a failure.",
      storage: "See how much space each person uses and set limits.",
      data: "Take a copy of everything, or delete the household.",
      members: "Who belongs to this household and what each person may do.",
      invitations: "Let someone join this household with a link.",
    },
    sections: {
      backups: "Backups",
      members: "Members",
      invitations: "Invitations",
      apps: "Apps",
      modules: "Modules",
      storage: "Storage",
      search: "Search",
      signIn: "Sign-in",
      data: "Household data",
    },
  },
  overview: {
    name: "Household name",
    renamed: "Household renamed.",
  },
  members: {
    roleOf: (person: string) => `Role of ${person}`,
    roleChanged: (person: string, role: string) =>
      `${person}'s role is now ${role}.`,
    /** For the household's name while that is unknown. */
    thisHousehold: "this household",
    signOut: "Sign out",
    signOutOne: (person: string) => `Sign out ${person}`,
    signOutQuestion: (person: string) => `Sign out ${person}?`,
    signOutEffect: (household: string, person: string) =>
      `Browsers, apps and connected devices such as phone backup lose access to ${household} until ${person} signs in again. Other households are not affected.`,
    revokeToo: (household: string) =>
      `Also revoke app passwords and access tokens for ${household}`,
    revokeTooAdvice: "Otherwise they keep working.",
    signedOut: (person: string) => `${person} was signed out.`,
    remove: "Remove",
    removeOne: (person: string) => `Remove ${person}`,
    removeQuestion: (person: string) => `Remove ${person}?`,
    removeEffect:
      "They lose access to this household at once. Unless they join again, their private calendar, contacts and task list, and any others that only they can see, are deleted after 30 days. Any that they share stay for the people who can see them.",
    removed: (person: string) => `${person} was removed.`,
  },
  invitations: {
    link: "Invitation link",
    once: "Shown only now. Send it to the person you invite.",
    copy: "Copy link",
    copied: "Link copied.",
    copyFailed: "The link could not be copied. Select it and copy it.",
    role: "Role",
    validFor: "Valid for",
    days: (count: number) => (count === 1 ? "1 day" : `${String(count)} days`),
    create: "Create link",
    pending: "Pending",
    none: "No pending invitations.",
    list: "Pending invitations",
    state: (expires: string, uses: number, most: number) =>
      `Expires ${expires} · used ${String(uses)} of ${String(most)}`,
    revoke: "Revoke",
    revokeOne: (role: string, expires: string) =>
      `Revoke ${role} invitation, expires ${expires}`,
    revoked: "Invitation revoked.",
  },
  joinRules: {
    title: "Join rules",
    intro:
      "People who sign in through a trusted provider and match a rule are asked whether to join. Without rules, people join only by invitation.",
    none: "No rules yet: the household is invite-only.",
    noProvider:
      "No sign-in provider is trusted for joining households. An instance admin can trust one.",
    provider: "Provider",
    match: "Match",
    emailDomain: "Email domain",
    claim: "Claim",
    value: "Value",
    joinsAs: "Joins as",
    emailAt: (domain: string) => `Verified email at ${domain}`,
    claimIs: (claim: string | null | undefined, value: string) =>
      `Claim ${claim ?? "(unnamed)"} is ${value}`,
    from: (provider: string, role: string) => `${provider} · joins as ${role}`,
    active: "Active",
    waiting: "Waiting for an instance admin",
    add: "Add rule",
    added: "Rule added. It admits nobody until an instance admin approves it.",
    remove: "Remove",
    removeOne: (rule: string) => `Remove rule ${rule}`,
    removed: "Rule removed.",
  },
  recoveries: {
    title: "Recovery links",
    intro:
      "An instance admin can issue a recovery link that lets someone set up a new sign-in. Each link issued for a member is listed here.",
    none: "No recovery link was issued for a member of this household.",
    /** `by` is null when the server does not say who made the link. */
    issued: (by: string | null, person: string) =>
      by === null
        ? `A recovery link was made for ${person}`
        : `${by} issued a recovery link for ${person}`,
    deletedAccount: "A deleted account",
    used: (when: string) => `Used ${when}`,
    unused: "Not used",
  },
  recoveryLinks: {
    title: "Let someone back in",
    intro:
      "When someone cannot sign in any more, make a recovery link and hand it to them privately.",
    choose: "Choose a person",
    people: "People",
    worksUntil: (when: string) => `A link works until ${when}`,
    runsServer: "Runs this server. Make their link on the server itself.",
    make: "Make link",
    makeOne: (person: string) => `Make link: ${person}`,
    makeQuestion: (person: string) => `Make a recovery link for ${person}?`,
    makeEffect: (username: string) =>
      `Whoever opens the link can take over the account ${username}, with everything it can see in Stube.`,
    effects: {
      once: "The link works once, for one hour.",
      ends: (person: string) =>
        `Using it ends ${person}'s sign-ins in browsers and Stube apps, then lets them add a new way to sign in.`,
      keeps:
        "Their passkeys, password, recovery codes, app passwords, access tokens and linked sign-ins keep working. So does any app that uses an app password or access token.",
      replaces: "It replaces the link that still works now.",
    },
    made: (person: string) => `Recovery link for ${person}`,
    madeAdvice: (until: string, person: string) =>
      `Works once, until ${until}. Whoever opens it can take over the account, so give it only to ${person}.`,
    link: "Recovery link",
    linkAdvice: "Shown only now. Stube cannot show it again.",
    copy: "Copy link",
    copied: "Link copied.",
    copyFailed: "The link could not be copied. Select it and copy it.",
    revoke: "Revoke link",
    revokeOne: (person: string) => `Revoke link: ${person}`,
    revoked: (person: string) => `${person}'s recovery link no longer works.`,
  },
  apps: {
    changed: (app: string, on: boolean) =>
      `${app} is ${on ? "on" : "off"}. Members' docks update when they next load Stube.`,
    reads: (apps: string) => `Can read: ${apps}`,
    deleteData: "Delete data",
    deleteDataOf: (app: string) => `Delete data of ${app}`,
    deleteQuestion: (app: string) => `Delete all data of ${app}?`,
    deleteEffect:
      "Everything the household stored in this app is deleted for good. Save what you want to keep first.",
    deleting: (app: string) => `Deleting the data of ${app}.`,
    typeToConfirm: (app: string) => `Type ${app} to confirm`,
  },
  data: {
    export: "Export",
    exportAdvice:
      "A ZIP archive of the calendars, contacts, tasks and workflows that belong to the household, readable without Stube. The download stays available for 7 days.",
    exportMissing:
      "The export does not contain files, notes, photos, music or tables, or what members keep private.",
    exportInstead:
      "Every member must save their own files: open Files, go to Home, then choose Details and Download ZIP. That ZIP holds notes, photos and music too. Do the same for each shared space. Open each table and export it.",
    exportAll: "Export household",
    delete: "Delete household",
    deleteEffect:
      "Deletes the household and everything in it for every member. Save what you want to keep first.",
    deleteQuestion: (household: string) => `Delete ${household}?`,
    deleteFinal:
      "Everybody loses access at once. After 30 days, all data of the household is deleted for good. Until then, whoever runs the server can bring it back. Backups and copies on devices are not deleted.",
    typeToConfirm: (household: string) => `Type ${household} to confirm`,
    deleted: (household: string) => `The household ${household} was deleted.`,
    accessEnds:
      "Members lose access now. For 30 days, whoever runs the server can bring the household back.",
    toSignIn: "Go to sign-in",
  },
  storage: {
    quotas: "Storage quotas",
    account: "Account",
    used: "Used",
    reserved: "Reserved",
    quota: "Quota",
    noLimit: "No limit",
    manage: "Manage",
    total: (accounts: number) =>
      `Total of ${String(accounts)} loaded account${accounts === 1 ? "" : "s"}`,
    storageOf: (person: string) => `Storage of ${person}`,
    change: "Change quota",
    changeOf: (person: string) => `Change quota of ${person}`,
    quotaOf: (person: string) => `Quota of ${person}`,
    quotaAdvice: "A quota below the current use only stops new uploads.",
    inGigabytes: "Quota in GB",
    invalid: (example: string) =>
      `Enter a number of gigabytes, such as 50 or ${example}.`,
    removeLimit: "Remove limit",
    changed: (person: string, size: string) =>
      `${person}'s quota is now ${size}.`,
    limitRemoved: (person: string) => `${person} has no storage limit now.`,
  },
  search: {
    language: "Search language",
    automatic: "Automatic (German, English)",
    /** A language by the server's English name for it, such as `german`. */
    nameOf: (language: string) =>
      language.charAt(0).toUpperCase() + language.slice(1),
    languageAdvice:
      "Automatic matches German and English word forms and umlauts in any spelling. A language matches only its own forms. Changing it rebuilds the search index.",
    changed: (language: string) =>
      `Search uses ${language} now. The search index is being rebuilt.`,
    rebuild: "Rebuild search index",
    rebuilding: "Rebuilding the search index…",
    rebuilt: "The search index was rebuilt.",
    rebuildingFor: "The search index is being rebuilt for the new language.",
    failed: "Rebuilding the search index failed. Try again later.",
    photos: {
      label: "Find photos by what they show",
      about:
        "Your server reads what is in the photos, so that a search for “dog” finds photos of dogs. Photos and searches stay on this server.",
      noWorker:
        "Photos cannot be found by what they show yet, because the photo worker is not set up on this server.",
      workerGone:
        "The photo worker has not answered for a while. Until it does, photos cannot be found by what they show.",
      guide: "Set up the photo worker",
      offQuestion: "Stop finding photos by what they show?",
      offDetail:
        "Stube deletes what it read in the photos of this household. The photos stay, and names, places and dates still find them. If you switch it on again, Stube reads all photos anew, which can take hours.",
      off: "Switch off",
    },
    faces: {
      label: "Recognise people in photos",
      about:
        "Stube finds the faces in your household's photos. Members can then name people under People in Photos and open their photos.",
      noWorker:
        "People cannot be found in photos yet, because the photo worker is not set up on this server.",
      workerGone:
        "The photo worker has not answered for a while. Until it does, no new people are found in photos.",
      onQuestion: "Recognise people in photos?",
      onDetail:
        "Stube looks for faces in all photos of this household, also in those of other members, and stores how each face looks. Ask the people in your photos first. Everything stays on this server. Members see only people in photos they can see, and guests see nobody. You can switch it off and delete all of it at any time.",
      on: "Switch on",
      kept: "The faces and names found so far are still stored.",
      delete: "Delete all face data",
      deleteQuestion: "Delete all face data?",
      deleteDetail:
        "Stube deletes all faces, people and names of this household. This cannot be undone. Your photos stay as they are.",
      deleting: "All face data is being deleted…",
      deleted: "All face data was deleted.",
    },
  },
  providers: {
    title: "Sign-in providers",
    intro:
      "People can sign in to this Stube with an account from another service, once they have linked it.",
    manage: "Manage sign-in providers",
    none: "No providers yet.",
    signInWith: (provider: string) => `Sign in with ${provider}`,
    edit: "Edit",
    editOne: (provider: string) => `Edit ${provider}`,
    add: "Add provider",
    addTitle: "Add a sign-in provider",
    added: (provider: string) =>
      `${provider} added. Link your own account under Account security.`,
    saved: "Provider saved.",
    name: "Name",
    nameAdvice: "Shown on the sign-in page, such as Kanidm.",
    shortName: "Short name",
    shortNameAdvice: "Part of the redirect URL. It cannot change later.",
    redirect: "Register this redirect URL at the provider:",
    copyRedirect: "Copy redirect URL",
    redirectCopied: "Redirect URL copied.",
    redirectCopyFailed: "Select the redirect URL to copy it.",
    issuer: "Issuer URL",
    issuerAdvice: "The provider's OpenID Connect issuer.",
    clientId: "Client ID",
    clientSecret: "Client secret",
    keepSecret: "Leave empty to keep the current one.",
    secretAdvice: "Stube stores it encrypted and never shows it again.",
    remove: "Remove provider",
    removeQuestion: (provider: string) => `Remove ${provider}?`,
    removeEffect:
      "Nobody can sign in with it any more, and join rules that use it are removed too.",
    removed: (provider: string) => `${provider} was removed.`,
  },
  modules: {
    show: "Show modules",
    none: "No module was installed here yet.",
    list: "Versions of modules",
    restart: "Restart Stube to finish. Until then, everything stays as it was.",
    states: {
      fetching: "Fetching it from GitHub…",
      checking: "Checking it…",
      ready: "Ready for your review. It does not run yet.",
      failed: "This version cannot be installed.",
      running: "Running",
      notRunning: "Approved, but not running",
      stops: "Runs until the next restart",
      kept: "Not running. Kept, so that you can go back to it.",
    },
    /** By the server's code for an approved version that does not run. */
    notRunning: {
      "restart-needed": "Starts with the next restart",
      "installing-off":
        "Does not run, because the server's settings file switches off installed modules.",
      disabled:
        "Does not run, because the server's settings file switches it off.",
      damaged:
        "Does not run, because its stored files are damaged. Add the same version again, or approve another one.",
      "replaced-by-folder":
        "Does not run, because the server's modules folder has a module with the same ID.",
      "folder-unreadable":
        "Does not run, because Stube could not read the server's modules folder. Check the folder, then restart.",
      "cannot-run":
        "Does not run, because it does not fit this version of Stube. Look for a newer version.",
    } as Readonly<Record<string, string>>,
    /** By the server's code for a version that failed. */
    failures: {
      "github-unreachable":
        "GitHub did not answer. Check the server's internet connection, then discard this entry and try again.",
      "github-busy":
        "GitHub wants fewer requests for now. Discard this entry and try again in an hour.",
      "repository-not-found": "GitHub has no public repository with this name.",
      "release-not-found": "The repository has no release of this version.",
      "release-changeable":
        "The author could still change this release. Ask them to turn on immutable releases in the repository and to publish the version again.",
      "file-missing":
        "The release does not have both files, module.toml and module.wasm.",
      "file-too-large": "A file of this release is too large.",
      "digest-mismatch": "A file is not the one that GitHub describes.",
      "version-mismatch": "The module itself names another version.",
      "id-invalid": "The module's ID is not valid.",
      "other-publisher":
        "Another repository already provides a module with this ID.",
      "id-taken": "Another module on this server has this ID.",
      "check-interrupted":
        "Stube stopped while it checked this version. Discard this entry before you try again.",
      "installing-off": "The server's settings file switches off installing.",
      "cannot-run": "This version cannot run here. For its author:",
    } as Readonly<Record<string, string>>,
    nowReady: (module: string) => `${module} is ready for your review.`,
    nowFailed: (module: string) => `${module} cannot be installed.`,
    add: "Add a module…",
    addTitle: "Add a module",
    addAdvice:
      "Stube fetches the version and checks it. It runs only after you approve it.",
    repository: "Repository on GitHub",
    repositoryAdvice: "Its address, or owner/name.",
    version: "Version",
    versionAdvice: "The exact number, such as 1.2.0.",
    fetch: "Fetch",
    review: "Review",
    reviewOne: (module: string) => `Review ${module}`,
    discard: "Discard",
    discardOne: (module: string) => `Discard ${module}`,
    question: (module: string, version: string) =>
      `Let ${module} ${version} run?`,
    trust:
      "Install a module only if you trust its author. Stube limits what it can reach, but it can use every record kept under its ID.",
    from: "Repository",
    fingerprint: "SHA-256 of its files",
    usedBefore: (module: string) =>
      `A module with this ID was used on this server before. ${module} will be able to use the records kept from it. Approving turns the module off in every household that had it on, until someone there turns it on again.`,
    lost: (running: string, approved: string) =>
      `Version ${running} still runs, and ${approved} has not started yet. If you approve this version now, only ${approved} is kept to go back to. To see first whether ${approved} works, cancel and restart Stube.`,
    lostAfterStop: (running: string, stopped: string) =>
      `Version ${running} still runs, but approving this version deletes it. Only ${stopped}, which was stopped, is kept to go back to. To keep ${running}, cancel and go back to it first.`,
    can: "What it can do",
    reads: "Reads records.",
    changes: "Creates and changes records.",
    deletes: "Can delete records.",
    asks: "An assistant asks every time.",
    isNew: "New",
    doesMore: "Can do more than before",
    gone: "No longer there",
    approve: "Approve",
    approved: (module: string) => `${module} starts with the next restart.`,
    keepsRunning: (module: string) => `${module} keeps running.`,
    goBackMenu: "Go back…",
    goBackTo: (module: string) => `Go back to ${module}`,
    goBack: "Go back to this version",
    startAgainMenu: "Start again…",
    startAgainOne: (module: string) => `Start again: ${module}`,
    startAgain: "Start again",
    stop: "Stop",
    stopOne: (module: string) => `Stop ${module}`,
    stopQuestion: (module: string) => `Stop ${module}?`,
    stopEffect:
      "It ends with the next restart. Its records stay, but nobody can read or export them until the module runs again. You can start it again here without a download.",
    willNotStart: (module: string) => `${module} will not start.`,
    stopped: (module: string) => `${module} ends with the next restart.`,
  },
  serverFolders: {
    title: "Folders on the server's disks",
    intro:
      "Choose which households may show a folder in Files. Their owners and admins then attach it under Mounts. Stube never changes the files in it.",
    show: "Show folders",
    none: 'The server\'s settings file names no folders yet. The guide "Mounted folders" describes how to add one.',
    list: "Folders",
    missing: "This folder was not there when Stube started. Check its disk.",
    unreadable:
      "Stube could not read this folder when it started. Check its disk.",
    overlaps:
      "Stube does not open this folder, because it overlaps the one where Stube keeps its own data. Name another folder in the settings file, then restart Stube.",
    fixed: "Set in the settings file",
    fixedHousehold: "Set in the settings file.",
    choose: "Choose households",
    chooseFor: (folder: string) => `Choose households for ${folder}`,
    question: (folder: string) => `Who may use ${folder}?`,
    effect:
      "A household you take away can no longer use the folder. The files on the disk stay.",
    households: "Households",
    everyone: "Every household",
    everyoneAdvice: "Those added later too.",
    nobody: "No household yet",
    changed: (folder: string, households: string) =>
      `${folder}: ${households}.`,
    notChanged: (folder: string, reason: string) =>
      `${folder} was not changed: ${reason}`,
    noneYet: "No folder is offered yet. Add the first one.",
    addedOverlaps:
      "Stube does not open this folder, because it overlaps the one where Stube keeps its own data. Remove it here and add another one.",
    diskGone: (disk: string) =>
      `Nobody can use this folder now. The settings file no longer names the disk "${disk}" it is on.`,
    restored:
      "The server was restored from a backup. Check that this is still the right folder. Nobody can use it until then.",
    missingNow: "This folder is not there now. Check its disk.",
    unreadableNow: "Stube cannot read this folder now. Check its disk.",
    use: "Use this folder",
    useFolder: (folder: string) => `Use this folder: ${folder}`,
    more: (folder: string) => `More for ${folder}`,
    changedMeanwhile:
      "Someone else made a change in the meantime. You now see the current state. Check it and try again.",
    goneMeanwhile: (folder: string) => `Someone else has removed ${folder}.`,
    name: "Name",
    addMenu: "Add a folder…",
    added: (folder: string) => `${folder} was added.`,
    renameMenu: "Rename…",
    renameTitle: (folder: string) => `Rename ${folder}`,
    renameEffect:
      "Households that attached the folder keep the name they gave it.",
    rename: "Rename",
    removeMenu: "Remove…",
    removeTitle: (folder: string) => `Remove ${folder}?`,
    removeEffect: "The files on the disk stay as they are.",
    unused: "No household can use this folder yet.",
    used: (households: string) =>
      `May use it now: ${households}. They can then no longer use it in Files.`,
    usedByAll:
      "Every household may use it now. They can then no longer use it in Files.",
    addedAgain:
      "If you add the same folder again later, it counts as a new one. Households have to attach it again, and earlier shares and links do not come back.",
    remove: "Remove",
    removed: (folder: string) =>
      `${folder} was removed. The files on the disk stay.`,
    /** The dialog that looks into the disks. */
    adding: {
      title: "Add a folder",
      intro:
        "Choose a folder on the server's disks. Stube shows what is in it and never changes it.",
      chooseDisk: "Choose a disk",
      folder: "Folder",
      up: "Up",
      foldersIn: (place: string) => `Folders in ${place}`,
      loading: "Loading…",
      nothingHere: "There is no folder here to add.",
      nothingInside: "No folders inside.",
      tooMany: "There are more folders than fit here.",
      nameAdvice: "Households see this name, not the place on the disk.",
      add: "Add folder",
      addNamed: (folder: string) => `Add ${folder}`,
    },
  },
  backups: {
    title: "Backups",
    none: "No backup recorded yet",
    noneAdvice:
      "Check that scheduled backups are enabled and separate storage is connected.",
    lastGood: (when: string) => `Last good backup: ${when}`,
    noSuccess: "No successful backup recorded.",
    stopped:
      "Backups have stopped. Check the schedule and reconnect the original storage.",
    full: "The backup destination is full. Free space there or choose another destination.",
    failed: "The last attempt failed.",
    failedAdvice:
      "Check the backup service log and reconnect the original storage before the next retry.",
    /** What the last update did about a copy of the database. */
    update: {
      copied: (when: string) =>
        `Last update: ${when}, with a copy of the database made first.`,
      noDestination: (when: string) =>
        `The last update (${when}) ran without a copy of the database, because no backup destination is set up.`,
      noStep: (when: string) =>
        `The last update (${when}) ran without the copy step, so no copy of the database was made first. The backup guide describes how to get one.`,
      withoutCopy: (when: string, reason: string | null) =>
        `Warning: the last update (${when}) ran without a copy of the database, because it could not be made: ${reason ?? "no reason recorded"}.`,
    },
    checkAgain: "Check again",
    recover: "How to recover",
    recoverSteps: [
      "A recorded success cannot confirm the copy still exists. Keep the old host offline. Have the operator run deep verification on a trusted copy on an empty replacement before restoring with the separately saved key. If either step fails, keep the replacement offline.",
      "Later changes will be lost. Reconnect external media separately. Review members, shares and sign-in methods. Revoke restored sessions and app passwords that should no longer work before reopening access.",
    ],
  },
};
