import { en as shared } from "../en.ts";

/** The texts of Admin in English, grouped by section. */
export const en = {
  /** Said the same way in Settings. */
  common: shared.common,
  roles: shared.roles,
  admin: {
    label: "Admin",
    forbidden: "Only household owners and admins can use Admin",
    sections: {
      overview: "Overview",
      members: "Members",
      invitations: "Invitations",
      apps: "Apps",
      storage: "Storage",
      search: "Search",
      signIn: "Sign-in",
      data: "Household data",
    },
  },
  overview: {
    name: "Household name",
    renamed: "Household renamed.",
    yourRole: (role: string) => `Your role: ${role}`,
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
      "They lose access to this household at once. Unless they join again, their private calendar, any calendars that only they can see, their private contacts and their private task list are deleted after 30 days. Any calendars that they share stay for the people who can see them.",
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
    makeOne: (person: string) => `Make a recovery link for ${person}`,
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
    revokeOne: (person: string) => `Revoke the link for ${person}`,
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
      "Everything the household stored in this app is deleted for good. Export what you want to keep first.",
    deleting: (app: string) => `Deleting the data of ${app}.`,
    typeToConfirm: (app: string) => `Type ${app} to confirm`,
  },
  data: {
    export: "Export",
    exportAdvice:
      "A ZIP archive of everything the household stored, readable without Stube. The download stays available for 7 days.",
    exportAll: "Export household",
    delete: "Delete household",
    deleteEffect:
      "Deletes the household and everything in it for every member. Export it first if you want to keep anything.",
    deleteQuestion: (household: string) => `Delete ${household}?`,
    deleteFinal:
      "Every member loses access at once, and all of the household's data is deleted for good.",
    typeToConfirm: (household: string) => `Type ${household} to confirm`,
    deleted: (household: string) => `The household ${household} was deleted.`,
    accessEnds: "Members lose access now.",
    toSignIn: "Go to sign-in",
  },
};
