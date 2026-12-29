/** The texts of Settings in English, grouped by section. */
export const en = {
  /** Said the same way in several places. */
  common: {
    cancel: "Cancel",
    close: "Close",
    save: "Save",
    tryAgain: "Try again",
  },
  /** Failures without words from the server. */
  problems: {
    answered: (status: number) => `The server answered ${String(status)}`,
    unreachable: "Stube could not be reached",
    unknown: "Something went wrong",
  },
  settings: {
    label: "Settings",
    groups: { you: "You", home: "This home", stube: "Stube" },
    sections: {
      profile: "Profile",
      security: "Security",
      sessions: "Sessions and devices",
      access: "App passwords and tokens",
      households: "Households",
      storage: "Storage",
      appearance: "Appearance",
      language: "Language",
      data: "My data",
    },
  },
  profile: {
    intro: "How your household sees you.",
    displayName: "Display name",
    username: "Username",
    email: "Email",
    verified: "Verified.",
    unverified: "Not verified. Your household admin can change it.",
    saved: "Profile saved.",
  },
  sessions: {
    intro: "Where you are signed in right now.",
    thisDevice: "This device",
    signedIn: (when: string) => `signed in ${when}`,
    lastUsed: (when: string) => `last used ${when}`,
    signOut: "Sign out",
    signOutOf: (client: string) => `Sign out ${client}`,
    signOutQuestion: (client: string) => `Sign out ${client}?`,
    signedOut: (client: string) => `${client} was signed out.`,
    everywhereAdvice:
      "Sign out your other devices at once. You choose whether this one stays signed in.",
    everywhere: "Sign out everywhere",
    everywhereQuestion: "Sign out everywhere?",
    everywhereEffect:
      "Browsers, apps, phone backup and connected assistants have to sign in again.",
    keepThis: "Keep this device signed in",
    revokeToo: "Also revoke app passwords and access tokens",
    revokeTooAdvice: "Otherwise they keep working.",
    othersSignedOut: "Your other devices were signed out.",
  },
  households: {
    intro: "The homes you belong to.",
    list: "Your households",
    current: "Current",
    switch: "Switch",
    switchTo: (household: string) => `Switch to ${household}`,
    members: (household: string) => `Members of ${household}`,
    membersAdvice:
      "These roles apply to this household only. Server administration is separate.",
    new: "New household",
    name: "Household name",
    create: "Create household",
    created: (household: string) =>
      `${household} was created. You are its owner.`,
    leaveEffect: (household: string) =>
      `Leaving ends your access to what ${household} holds.`,
    leave: "Leave",
    leaveOne: (household: string) => `Leave ${household}`,
    leaveQuestion: (household: string | undefined) =>
      `Leave ${household ?? "this household"}?`,
    leaveToOther:
      "You lose access to its content at once, and Stube switches you to another household.",
    leaveLast:
      "You lose access to its content at once. It is your only household, so you are signed out.",
    leavePrivate:
      "Unless you join again, your private calendar, calendars that only you can see, your private contacts and your private task list are deleted after 30 days. Nobody can read them until then. Calendars that you share stay for the people who can see them.",
    leaveAction: "Leave household",
    leftSwitch: (household: string | undefined) =>
      `You left ${household ?? "the household"}. Switch to another household to keep using Stube.`,
    leftSignOut: (household: string | undefined) =>
      `You left ${household ?? "the household"}. Sign out from the account menu to finish.`,
  },
  storage: {
    intro: "How much space you use.",
    yours: "Your storage",
    usedOf: (used: string, limit: string) => `${used} of ${limit} used`,
    used: (used: string) => `${used} used`,
    noLimit: "No limit set for your account.",
    reserved: (size: string) => `${size} is reserved for uploads in progress.`,
    full: "Your storage is full.",
    nearlyFull: "Your storage is nearly full.",
    fullEffect:
      "New uploads are refused until there is room or your quota is raised.",
    largerRefused: (size: string) => `A file larger than ${size} is refused.`,
    trashCounts:
      "Files in the trash still count until they are deleted for good.",
    household: "Household",
    householdUsed: "Household used",
    householdReserved: "Reserved for uploads",
    householdQuota: "Household quota",
    householdNoLimit: "No limit",
  },
  appearance: {
    intro: "How Stube looks and moves on your desktop.",
    unsaved:
      "Your desktop could not be loaded, so these choices last until you reload the page.",
    system: "System",
    systemAdvice: "Follows this device's settings.",
    theme: "Theme",
    light: "Light",
    dark: "Dark",
    contrast: "Contrast",
    moreContrast: "More contrast",
    motion: "Motion",
    reduceMotion: "Reduce motion",
    reduceMotionAdvice: "Windows and menus fade instead of moving.",
    dock: "Dock position",
    bottom: "Bottom",
    left: "Left",
    right: "Right",
    elsewhere: "Appearance can be changed in the Stube desktop.",
  },
  language: {
    intro: "The language Stube uses for you on the web.",
    device: "Same as this device",
    deviceAdvice: "Each device uses its own language.",
    /** Each language by its own name, the same in every catalogue. */
    english: "English",
    german: "Deutsch (du)",
    formalGerman: "Deutsch (Sie)",
    progress:
      "The desktop is in German too. Settings, Admin and the apps are still in English, and follow with later updates.",
    later: "Saved. Stube uses it the next time you load the page.",
  },
  data: {
    intro: "Take a copy of your data, or delete your account.",
    export: "Export",
    exportAdvice:
      "A ZIP archive of your account and of what you stored in this household, readable without Stube. The download stays available for 7 days.",
    exportMine: "Export my data",
    delete: "Delete account",
    deleteEffect:
      "Deletes your account and signs you out everywhere. You leave every household; what you shared there stays with the household. If you are the only owner of a household, make someone else owner or delete the household first.",
    deleteQuestion: "Delete your account?",
    deleteFinal:
      "This cannot be undone. Export your data first if you want to keep it.",
    deletePrivate:
      "Your private calendar, calendars that only you can see, your private contacts and your private task list are deleted at once, in every household. Calendars that you share stay for the people who can see them.",
    typeToConfirm: (username: string) => `Type ${username} to confirm`,
    deleted: "Your account was deleted.",
    signedOut: "You are signed out everywhere.",
    toSignIn: "Go to sign-in",
  },
  export: {
    preparing: "Preparing the export…",
    download: "Download the export",
    failed: "The export failed. Try again later.",
  },
};
