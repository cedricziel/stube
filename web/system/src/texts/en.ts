/** The account a phone syncs with. */
type Account = "CalDAV" | "CardDAV";

/** A translation's way to say what the server says in English. */
interface ServerProblems {
  /**
   * By the last part of the problem's `type`: texts that say it all. Without `detail`, the
   * server's own detail follows.
   */
  readonly known: Readonly<Record<string, { title: string; detail?: string }>>;
  /** Any other problem, with the server's title. */
  failed(words: string): string;
  /** The server's detail on a problem or a field. */
  says(words: string): string;
}

/** The texts of Settings in English, grouped by section. */
export const en = {
  /** Said the same way in several places. */
  common: {
    cancel: "Cancel",
    close: "Close",
    create: "Create",
    done: "Done",
    save: "Save",
    tryAgain: "Try again",
  },
  /** Failures without words from the server. */
  problems: {
    answered: (status: number) => `The server answered ${String(status)}`,
    unreachable: "Stube could not be reached",
    unknown: "Something went wrong",
    /** Null in the server's own language. */
    server: null as ServerProblems | null,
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
    unsaved: (count: number) =>
      `Text in ${count === 1 ? "1 note" : `${String(count)} notes`} is only on this device. Signing out deletes it. To keep it, cancel and open Notes first.`,
    signOutAndDelete: "Sign out and delete",
  },
  security: {
    intro: "What proves that it is you when you sign in.",
  },
  passkeys: {
    title: "Passkeys",
    none: "No passkeys yet.",
    addedAt: (when: string) => `added ${when}`,
    maybeCopied:
      "This passkey may have been copied. Remove it unless you copied it yourself.",
    name: "Passkey name",
    nameAdvice: "Helps you tell your passkeys apart, such as “Phone”.",
    /** The name of a passkey that got none. */
    unnamed: "Passkey",
    add: "Add passkey",
    added: "Passkey added.",
    notAdded: "No passkey was added.",
    exists: "This device already has a passkey for your account.",
    unsupported: "This browser cannot create passkeys.",
    remove: "Remove",
    removeOne: (name: string) => `Remove passkey ${name}`,
    removeQuestion: (name: string) => `Remove passkey ${name}?`,
    removeEffect: "It no longer signs you in.",
    removed: (name: string) => `${name} was removed.`,
  },
  password: {
    title: "Password and authenticator",
    intro:
      "A password always comes with a code from an authenticator app. Setting one replaces the password and authenticator you had.",
    done: "Your password and authenticator are set.",
    change: "Change password",
    setUp: "Set up a password",
    new: "New password",
    repeat: "Repeat password",
    differ: "The passwords differ.",
    scan: "Open your authenticator app and scan the QR code, or add the key by hand. Then enter the 6-digit number the app shows.",
    qrCode: "QR code for your authenticator app",
    openApp: "Open in an authenticator app",
    key: "Setup key",
    copyKey: "Copy key",
    keyCopied: "Key copied.",
    keyCopyFailed: "Could not copy. Select the key instead.",
    code: "Code from the app",
    set: "Set password",
    saved: "Password and authenticator saved.",
  },
  recoveryCodes: {
    title: "Recovery codes",
    intro:
      "Recovery codes sign you in when you have no passkey or authenticator at hand.",
    none: "You have no recovery codes. Without them, a lost passkey or authenticator can leave you locked out.",
    once: "Shown only now. Keep them somewhere safe; each one signs you in once.",
    copy: "Copy codes",
    copied: "Codes copied.",
    copyFailed: "The codes could not be copied. Select them and copy them.",
    create: "Create recovery codes",
    createNew: "Create new recovery codes",
    createQuestion: "Create new recovery codes?",
    createEffect: "Your current recovery codes stop working.",
    createCodes: "Create codes",
  },
  /** App passwords and access tokens. */
  access: {
    intro: "Sign-ins for the apps and scripts that act as you.",
    all: "All app passwords and tokens",
    apps: "Apps",
    revoke: "Revoke",
    revokeOne: (name: string) => `Revoke ${name}`,
    neverUsed: "Never used",
    lastUsed: (when: string) => `last used ${when}`,
  },
  appPasswords: {
    title: "App passwords",
    intro:
      "Apps that cannot sign in with a passkey, such as a music or calendar app, use an app password. Create one per device, so you can revoke it alone.",
    none: "No app passwords yet.",
    create: "Create app password",
    notNeeded: "No app here needs an app password.",
    describe: "Name the device and choose the apps it may use.",
    once: "Shown only now. Enter it in the app together with your user name.",
    createdAt: (when: string) => `created ${when}`,
    unconfirmed: (name: string, revoke: string) =>
      `The server did not confirm the app password for ${name}. An unused one may exist. If it is in this list, choose ${revoke} and create a new one.`,
    slow: "There is no answer yet. You can wait or cancel. If you cancel, an unused app password may exist.",
    created: (name: string) => `App password for ${name}`,
    username: "User name",
    password: "Password",
    server: (app: string) => `${app} server`,
    deviceName: "Device name",
    copy: "Copy password",
    copied: "Password copied.",
    copyFailed: "The password could not be copied. Select it and copy it.",
    revoked: (name: string) => `${name} can no longer sign in.`,
  },
  tokens: {
    title: "Access tokens",
    intro:
      "Scripts and tools use a token to call the Stube API as you, in this household. A token expires; revoke it as soon as you no longer need it.",
    none: "No tokens yet.",
    create: "Create token",
    describe: "Name the token and choose what it may do.",
    created: (name: string) => `Token ${name}`,
    once: "Shown only now. Store it where the script or tool reads it.",
    readOnly: (app: string) => `${app} (read only)`,
    readAndChange: (app: string) => `${app} (read and change)`,
    expires: (when: string) => `expires ${when}`,
    expiresAt: (when: string) => `Expires ${when}.`,
    name: "Name",
    allowChanges: "Allow changes",
    expiresAfter: "Expires after",
    days: (count: number) => `${String(count)} days`,
    year: "1 year",
    copy: "Copy token",
    copied: "Token copied.",
    copyFailed: "The token could not be copied. Select it and copy it.",
    revoked: (name: string) => `${name} no longer works.`,
  },
  /** Connecting a phone by hand. */
  phone: {
    title: (app: string) => `Connect a phone to ${app}`,
    list: "Connected phones",
    none: "No phone connected yet.",
    byHand: "Connect by hand",
    byHandAdvice:
      "Create an app password for the phone. Then enter it there with these values.",
    describe: "Name the phone, so you can disconnect it alone.",
    once: "Shown only now. Enter it on the phone with the other values.",
    alsoOpens: (apps: string) => `Also opens ${apps}`,
    lastUsed: (when: string) => `Last used ${when}`,
    disconnect: "Disconnect",
    disconnectOne: (name: string) => `Disconnect ${name}`,
    disconnectQuestion: (name: string) => `Disconnect ${name}?`,
    disconnectEffect:
      "It stops syncing. What it already downloaded can stay on it.",
    disconnectAlso: (apps: string) => `It also stops opening ${apps}.`,
    server: "Server address",
    username: "Username",
    password: "App password",
    copy: "Copy",
    copyOne: (label: string) => `Copy ${label.toLowerCase()}`,
    copied: (label: string) => `${label} copied.`,
    copyFailed: (label: string) =>
      `The ${label.toLowerCase()} could not be copied. Select it and copy it.`,
    reachable:
      "The phone must be able to reach this address, also away from home.",
    onlyHere:
      "A phone cannot use this address, because it only works on the server itself. The person who runs this server can change it.",
    notSecure:
      "A phone cannot use this address, because it does not start with https. The person who runs this server can change it.",
    device: "Device",
    systems: { iphone: "iPhone", android: "Android", mac: "Mac" },
    /** The steps on each system; menus are named as that system names them. */
    iphone: (app: string, account: Account) => [
      `Open the iPhone’s Settings, then Apps, ${app} and ${account === "CardDAV" ? "Contact Accounts" : "Calendar Accounts"}.`,
      `Tap Add Account, then ${account === "CardDAV" ? "Other" : "Add Other Account"}, then Add ${account} Account.`,
      "Enter the server address, username and app password, then save.",
    ],
    mac: (account: Account) => [
      "Open System Settings on the Mac, then Internet Accounts.",
      `Click Add Account, then Add Other Account, then ${account} account.`,
      "Enter the username, app password and server address. If the Mac asks for an account type, choose Manual.",
    ],
    androidNeeds: (account: Account) =>
      `Android has no ${account} account of its own, so it needs an extra app.`,
    android: (app: string, account: Account) => [
      `Install an app that syncs ${account} from your app store.`,
      "In that app, add an account with the server address, username and app password.",
      `Select Private and Household and let the app sync. They then appear in your phone’s ${app.toLowerCase()} app.`,
    ],
    /** The same for Tasks, whose lists go to the app for reminders. */
    reminders: {
      iphone: [
        "Open the iPhone’s Settings, then Apps, Reminders and Reminders Accounts.",
        "Tap Add Account, then Other, then Add CalDAV Account.",
        "Enter the server address, username and app password. Turn on Reminders, then save.",
        "Your lists appear in Reminders with the names they have in Stube. Decline any offer to merge or upload.",
      ],
      mac: [
        "Open System Settings on the Mac, then Internet Accounts.",
        "Click Add Account, then Add Other Account, then CalDAV account.",
        "Enter the username, app password and server address. If the Mac asks for an account type, choose Manual.",
        "Turn on Reminders. Your lists appear there with the names they have in Stube. Decline any offer to merge or upload.",
      ],
      android: [
        "Install the apps DAVx5 and Tasks.org. DAVx5 syncs your lists, and Tasks.org shows them.",
        "In DAVx5, add an account with the server address, username and app password.",
        "Select your lists and let DAVx5 sync. They then appear in Tasks.org.",
      ],
    },
    use: (app: string, account: Account) =>
      `In ${app}, use Private for your own ${account === "CardDAV" ? "contacts" : "events"} and Household for shared ones. Decline any offer to merge or upload.`,
    check:
      "Save a test contact on the device, then look in Stube whether it is in Private or in Household.",
    changeDefault: (app: string) =>
      `To change it, choose another Default Account in the settings of ${app}.`,
  },
  /** Setting a device up with a code or a file. */
  deviceSetup: {
    intro:
      "Connects the apps that are already on a device, such as its calendar. You choose what they show, and type no address and no password. Photos and Files have their own Stube apps.",
    /** Before the name of the button `here`. */
    fromHere:
      "Set up a phone or tablet from here with a code. On a Mac, open this page there and choose",
    here: "Set up this device",
    other: "Set up another device",
    otherAdvice: "The other device scans a code and shows the next steps.",
    androidAdvice:
      "The next page opens the app DAVx5 with everything filled in.",
    fileAdvice:
      "The next page gives you a file for this device and shows how to install it.",
    codeOf: (name: string) => `QR code that sets up ${name}`,
    scan: (name: string, until: string) =>
      `Scan this code with the camera of ${name}. It works once, until ${until}. Do not show it to anyone else: it connects a device to your account.`,
    expired: "This code has expired.",
    beforeOther:
      "An iPhone or iPad must open the code in Safari. An Android phone needs the app DAVx5, so install that first.",
    beforeAndroid:
      "Android needs an extra app for this. Install the app DAVx5 first.",
    beforeFile: "Use Safari. Other browsers may not offer to install the file.",
    removeOld:
      "If you added one of the apps below to the device by hand before, remove that account from it first. Otherwise you see everything twice.",
    nameAdvice: "You see it in the list of connected phones.",
    replaces: (name: string) =>
      `${name} is already connected. This setup replaces that connection once the device uses it. For another device, enter another name.`,
    /** A new file replaces the one that an Apple device has. */
    leftOut:
      "An app that you leave out is removed from this device if a setup added it before.",
    leftOutOther:
      "On an iPhone, iPad or Mac, an app that you leave out is removed if a setup added it before.",
    keeps: (name: string) =>
      `A connection called ${name} opens an app that you did not choose here, so it stays. You can disconnect it in the list of connected phones.`,
    newCode: "Make a new code",
    showCode: "Show code",
    replaceAndShow: "Replace and show code",
    continue: "Continue",
    replaceAndContinue: "Replace and continue",
  },
  roles: {
    owner: "Owner",
    admin: "Admin",
    member: "Member",
    guest: "Guest",
    /** The person's own role in a list of members. */
    yours: (role: string) => `${role} (you)`,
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
      "The desktop, Settings and Admin are in German too. The apps are still in English, and follow with later updates.",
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
