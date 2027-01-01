/** One contact, or several from a file. */
type What = "contact" | "contacts";
const these = { contact: "this contact", contacts: "these contacts" };

const contacts = (count: number, shown = String(count)) =>
  `${shown} ${count === 1 ? "contact" : "contacts"}`;
const are = (count: number) => (count === 1 ? "is" : "are");

const everyone = "Everyone in your household except guests";
const refreshed = "Copies on their phones go away at the next refresh.";
const signIn = "Reload the page and sign in again.";
/** Which contacts only this person sees. */
const alone = (locks: boolean) => (locks ? "with a lock" : "marked Private");
/** What to say without a sign-in, and when nobody knows whether something was done. */
const lost = (done: string, asked: string, again: string) => ({
  out: `You are signed out, so nothing can be ${done} here. ${signIn}`,
  unknown: `The server did not answer, so it is not known whether ${asked}. Try again: ${again} only once.`,
});

/** Contacts in English. */
export const en = {
  contacts: "Contacts",
  /** With the number as the person's region writes it. */
  count: contacts,
  cancel: "Cancel",
  close: "Close",
  delete: "Delete",
  done: "Done",
  save: "Save",
  tryAgain: "Try again",
  addressBook: "Address book",
  addressBooks: "Address books",
  /** What the two address books are called that nobody added. */
  names: { private: "Private", shared: "Household" },
  page: {
    newContact: "New contact",
    more: "More actions",
    connect: "Connect a phone",
    connectElsewhere:
      "Open Settings on the web and choose App passwords and tokens.",
    import: "Import contacts",
    newBook: "New address book",
    deletedBooks: "Deleted address books",
    saveAsFile: (name: string) => `Save ${name} as a file`,
    refresh: "Refresh",
    find: "Find by name, number, email or company",
    someBooks: (shown: number, all: number) =>
      `${String(shown)} of ${String(all)} address books`,
    allBooks: (all: number) => `All ${String(all)} address books`,
    loading: "Loading contacts",
    loadFailed: "Could not load contacts",
    /** `more` when the list goes on. */
    found: (count: number, more: boolean) =>
      `${String(count)}${more ? "+" : ""} found`,
    noBook: "No address book is chosen",
    noMatch: "No matching contacts",
    nobody: (query: string) =>
      `Nobody here has “${query}” in their name, numbers, emails or company.`,
    none: "No contacts yet",
    start:
      "Add someone, import a file from another address book, or connect a phone.",
    choose: "Choose a contact",
  },
  /** Who sees what is in the list. `locks`: their own have a lock, and not only a name. */
  seen: {
    mixed: (locks: boolean) =>
      `Only you see contacts ${alone(locks)}. Other people see the rest.`,
    others: "Other people see these contacts too.",
    household: `${everyone} sees these contacts.`,
    you: "Only you see these contacts in Stube.",
    some: (locks: boolean) =>
      `Only you see the contacts ${alone(locks)}. ${everyone} sees the others.`,
    someShort: (locks: boolean) => `Only you see contacts ${alone(locks)}.`,
  },
  /** The menu of a contact or an address book. */
  menu: {
    of: (name: string) => `Actions for ${name}`,
    open: "Open",
    edit: "Edit",
    move: "Move to another address book",
    moveTo: (name: string) => `Move to ${name}`,
    show: "Show",
    hide: "Hide",
    share: "Share address book",
    rename: "Rename",
    leave: "Leave address book",
    takeOver: "Take over address book",
  },
  /** What was done. */
  did: {
    saved: "Contact saved",
    deleted: "Contact deleted",
    restored: "Contact restored",
    moved: (to: string) => `Contact moved to ${to}`,
    bookAdded: (name: string) => `${name} added`,
    bookRenamed: (name: string) => `${name} renamed`,
    bookRestored: (name: string) => `${name} restored`,
    bookDeleted: (name: string) => `${name} deleted`,
    bookLeft: (name: string) => `${name} left`,
    bookTaken: (name: string) => `${name} is yours now`,
  },
  /** Why something is not as they expect. */
  notices: {
    denied: "You cannot do this any more, so nothing was changed.",
    gone: "This contact is not in the address book any more.",
    goneOnMove: "This contact or its new address book is not there any more.",
    bookGone: "This address book is not there any more.",
    /** `here`: the contact is open and shows the newer version. */
    changed: (moving: boolean, here: boolean) =>
      `Someone else changed this contact in the meantime, so it was not ${moving ? "moved" : "deleted"}. ${here ? "This is the newer version." : "Look at it before you try again."}`,
  },
  /** The list of address books. */
  books: {
    label: "Address books to show",
    you: "Only you",
    household: everyone,
    /** The people of `audience`, on their own. */
    people: (who: string) => who,
    from: (owner: string | undefined, change: boolean) =>
      `${owner ? `From ${owner}` : "Shared with you"}${change ? "" : ", only to look at"}`,
    /** Its owner has left. */
    left: (change: boolean) =>
      `Its owner has left${change ? "" : ", only to look at"}`,
    more: (name: string) => `More for ${name}`,
  },
  /** Who sees a contact, and what this person can do with it. */
  audience: {
    /** Who else sees it is not known. */
    unknown: "You and other people",
    /** This person, those with a known name, and so many others. */
    people: (names: string[], others: number) => {
      const rest = `${String(others)} other ${others === 1 ? "person" : "people"}`;
      const all = ["You", ...names, ...(others ? [rest] : [])];
      return `${all.slice(0, -1).join(", ")} and ${all.at(-1) ?? ""}`;
    },
    you: (what: What) =>
      `Only you see ${these[what]} in Stube. Whoever runs the server can reach the stored data.`,
    chosen: (who: string, what: What) => `${who} can see ${these[what]}.`,
    household: (what: What, change: boolean) =>
      `${everyone} can see${change ? " and change" : ""} ${these[what]}.`,
    onlyLook: " You can only look at it.",
    /** Added when its owner is someone else. */
    more: (owner: string | undefined) =>
      ` ${owner ?? "Its owner"} can share this address book with more people.`,
    /** Added when its owner has left. */
    left: (take: boolean) =>
      ` Its owner has left.${take ? " You can take over this address book." : ""}`,
  },
  /** The labels that Stube knows. Any other one is the person's own words. */
  labels: {
    mobile: "Mobile",
    home: "Home",
    work: "Work",
    main: "Main",
    "home fax": "Home fax",
    "work fax": "Work fax",
    fax: "Fax",
    pager: "Pager",
    other: "Other",
  },
  /** Choosing a label. */
  label: {
    label: "Label",
    ownWords: "Own words",
    none: "No label",
    own: "Own label",
  },
  /** The page of a contact. */
  contact: {
    unnamed: "Contact",
    back: "Back to contacts",
    loading: "Loading contact",
    loadFailed: "Could not load this contact",
    phone: "Phone",
    phones: "Phone numbers",
    email: "Email",
    emails: "Email addresses",
    address: "Address",
    addresses: "Addresses",
    about: "About",
    more: "More",
    empty: "Nothing else is saved for this contact yet.",
    otherApp: "Saved by another app",
    /** What other apps save, by the server's word for it, and fields that Stube cannot read. */
    kinds: {
      nickname: "Nickname",
      website: "Website",
      "instant message": "Instant message",
      "social profile": "Social profile",
      anniversary: "Anniversary",
      date: "Date",
      "related person": "Related person",
      role: "Role",
      department: "Department",
      birthday: "Birthday",
      company: "Company",
      "job title": "Job title",
      notes: "Notes",
      name: "Name",
      "name parts": "Name parts",
    },
  },
  /** The fields of a contact, by the server's name for them. */
  fields: {
    first_name: "First name",
    last_name: "Last name",
    prefix: "Title before the name",
    middle_name: "Middle name",
    suffix: "Suffix",
    name: "Shown as",
    company: "Company",
    job_title: "Job title",
    notes: "Notes",
  },
  /** The parts of an address. */
  address: {
    street: "Street and number",
    extended: "Apartment or building",
    po_box: "Post office box",
    postal_code: "Postal code",
    city: "City",
    region: "State or region",
    country: "Country",
  },
  form: {
    new: "New contact",
    nameSection: "Name",
    moreNames: "More name fields",
    nameEmpty: "Empty: made from the name or company",
    photo: "Photo",
    photoFile: "Photo file",
    choosePhoto: "Choose photo",
    changePhoto: "Change photo",
    removePhoto: "Remove photo",
    photoUnreadable:
      "This file cannot be shown as a picture. Choose another one.",
    keptAsIs: "Saved by another app. Stube keeps it as it is.",
    phones: {
      title: "Phone",
      value: "Number",
      row: (at: number) => `Number ${String(at)}`,
      remove: (at: number) => `Remove number ${String(at)}`,
      add: "Add number",
    },
    emails: {
      title: "Email",
      value: "Email address",
      row: (at: number) => `Email ${String(at)}`,
      remove: (at: number) => `Remove email ${String(at)}`,
      add: "Add email",
    },
    addresses: {
      title: "Address",
      row: (at: number) => `Address ${String(at)}`,
      remove: (at: number) => `Remove address ${String(at)}`,
      add: "Add address",
    },
    birthday: "Birthday",
    day: "Day",
    month: "Month",
    year: "Year",
    noMonth: "None",
    optional: "Optional",
    /** What is wrong with what was entered. */
    noName: "Enter a name, a company, a number or an email address.",
    noDay:
      "Choose a day and a month that exist. The year can stay empty, or has four digits.",
    /** What the person had typed, when it could not be saved. */
    entered: "You had entered:",
    removed: "(removed)",
    newPicture: "A new picture",
    gone: "This contact is not in the address book any more, so nothing was saved.",
    newer:
      "Someone else changed this contact in the meantime, so nothing was saved. This is the newer version.",
    idle: "Nothing is changed yet. Enter it again and save, or choose Cancel to keep the newer version.",
    out: "You are signed out, so nothing can be saved here. What you entered stays on this page. Copy what you need, then reload the page and sign in again.",
    tooOld:
      "This save is too old to repeat, and may have worked. Look for the contact in the list before you save again.",
    full: (book: string) =>
      `${book} is full. Delete a contact there before you add another one.`,
    tooLarge:
      "This contact is too large. Shorten the notes or remove the photo.",
    nothingSaved: "Nothing was saved.",
    changeUnknown:
      "Could not confirm the save. The change may already be in the address book. Try again: it is made only once.",
    addUnknown:
      "Could not confirm the save. The contact may already be in the address book. Try again: it is added only once.",
    failed: "Could not save. Check your connection and try again.",
    discardTitle: "Discard what you entered?",
    discardAbout: "It is not saved.",
    keepEditing: "Keep editing",
    discard: "Discard",
  },
  deleteContact: {
    title: (name: string) => `Delete “${name}”?`,
    you: "This deletes your contact in Stube and on your phones. Only you see it. It can be brought back for 30 days.",
    people:
      "This deletes the contact for everyone who sees this address book and on their phones. It can be brought back for 30 days.",
    household:
      "This deletes the contact for everyone in the household and on their phones. It can be brought back for 30 days.",
    action: "Delete contact",
    lost: lost("deleted", "it was deleted", "it is deleted"),
  },
  move: {
    /** The question where to. */
    where: (name: string) => `Move “${name}”`,
    continue: "Continue",
    title: (name: string, to: string) => `Move “${name}” to ${to}?`,
    action: (to: string) => `Move to ${to}`,
    stillYou: "Only you see it there, as now.",
    onlyYou: `The others will no longer see this contact. ${refreshed}`,
    shared: `${everyone} will see and can change this contact.`,
    people: (who: string) => `${who} will see this contact.`,
    household: `${everyone} will see this contact.`,
    /** What those lose who see it now. */
    lose: ` Who sees only the old address book will no longer see this contact. ${refreshed}`,
    conflict: (to: string) =>
      `${to} already has this contact, or an earlier try still runs. Look there before you try again.`,
    full: (to: string) =>
      `${to} is full. Delete a contact there before you move this one.`,
    lost: lost("moved", "it was moved", "it is moved"),
  },
  deleteBook: {
    title: (name: string) => `Delete “${name}”?`,
    description: (contacts: string | undefined, shared: boolean) =>
      [
        contacts
          ? `This deletes the address book with its ${contacts}, also on your phones.`
          : "This deletes the address book. It has no contacts.",
        ...(shared ? ["The others no longer see it."] : []),
        "You can restore it for 30 days under More actions, Deleted address books.",
        ...(shared ? ["Then only you see it."] : []),
      ].join(" "),
    action: "Delete address book",
    lost: lost("deleted", "it was deleted", "it is deleted"),
  },
  leave: {
    title: (name: string) => `Leave “${name}”?`,
    household: (name: string, change: boolean) =>
      `This ends only the share with your name. You still see “${name}”, because the whole household has it${change ? ", but you may no longer be able to change it" : ""}.`,
    people: (name: string, owner: string | undefined) =>
      `You no longer see “${name}” and its contacts, also on your phones. Only ${owner ?? "its owner"} can share it with you again.`,
    ownerless: (name: string) =>
      `You no longer see “${name}” and its contacts, also on your phones. It has no owner now who could share it with you again.`,
    lost: lost("changed", "you left", "you leave"),
  },
  /** An address book whose owner has left gets a new one. */
  takeOver: {
    title: (name: string) => `Take over “${name}”?`,
    description: (change: boolean) =>
      `Its owner has left. You become its owner, so you can ${change ? "" : "change its contacts, and "}share, rename and delete it. Nobody else gets or loses access.`,
    hasOwner: "This address book has an owner now.",
    full: "You have 20 address books, which is the most that one person can have. A deleted one counts until it is gone for good.",
    lost: lost("changed", "the address book is yours", "you take it over"),
  },
  /** An address book gets a name. */
  naming: {
    new: "New address book",
    rename: (name: string) => `Rename “${name}”`,
    aboutNew:
      "Only you see this address book and the contacts in it, until you share it. It also appears on your connected phones.",
    aboutRename: (shared: boolean) =>
      `Its contacts stay as they are.${shared ? " Everyone who sees it gets the new name." : ""}`,
    name: "Name",
    add: "Add address book",
    tooOld:
      "This save is too old to repeat, and may have worked. Look at your address books before you save again.",
    lostNew: lost("saved", "it was saved", "it is added"),
    lostRename: lost("saved", "it was saved", "it is changed"),
  },
  /** The address books that can be restored. */
  deleted: {
    title: "Deleted address books",
    description:
      "You can restore an address book for 30 days, with all its contacts. Only you see it.",
    until: (day: string) => `, until ${day}`,
    none: "You have no deleted address books.",
    loadFailed: "Could not load the deleted address books.",
    tooLate: (name: string) => `“${name}” cannot be restored any more.`,
    signedOut: `You are signed out. ${signIn}`,
    unknown:
      "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
  },
  /** What was deleted from or replaced in one address book. */
  recent: {
    title: "Recently deleted",
    in: (book: string) => `Recently deleted in ${book}`,
    description: (book: string) =>
      `Contacts deleted or replaced in ${book} can be restored for 30 days.`,
    deleted: (day: string, until: string) =>
      `Deleted on ${day}. Until ${until}.`,
    replaced: (day: string, time: string, until: string) =>
      `Version before the change on ${day}, ${time}. Until ${until}.`,
    none: "Nothing was deleted or replaced in this address book in the last 30 days.",
    loadFailed: "Could not load what was deleted from this address book.",
    question: (name: string) => `Restore the earlier version of “${name}”?`,
    replaces:
      "If the contact is still there, this replaces its current version. The current version is kept in Recently deleted.",
    confirm: "Restore earlier version",
    tooLate: (name: string) => `“${name}” cannot be restored any more.`,
    full: (book: string) =>
      `${book} is full. Delete a contact there before you restore one.`,
    unreadable: (name: string) =>
      `“${name}” cannot be read, so it cannot be restored.`,
    signedOut: `You are signed out. ${signIn}`,
    unknown:
      "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
  },
  share: {
    about:
      "“Can see” is for looking at the contacts. “Can change” is also for adding, changing and deleting them. Only you can share, rename or delete the address book.",
    /** What the shared dialog calls an address book and what is in it. */
    words: { kind: "address book", one: "contact", many: "contacts" },
  },
  /** Saving an address book as a file. */
  file: {
    saved: (name: string) => `${name} saved`,
    /** The household's book and their own are called what every household calls them. */
    named: (name: string) => `${name} contacts`,
    failed: (name: string, why: string) => `${name} could not be saved. ${why}`,
    signedOut: `You are signed out. ${signIn}`,
    denied: "You cannot open this address book any more.",
    app: "Try again, update the app, or save it from Contacts on the web.",
    connection: "Check your connection and try again.",
  },
  import: {
    title: "Import contacts",
    finished: "Import finished",
    about:
      "Choose a contacts file (.vcf) that you saved from another address book. You see what will happen before anything is added.",
    file: "Contacts file",
    choose: "Choose file",
    chooseOther: "Choose another file",
    checking: "Checking the file",
    /** What an import will do. */
    willAdd: (count: number, book: string) =>
      `${contacts(count)} will be added to ${book}.`,
    nothingNew: "There is no new contact in this file.",
    nothingFits: "No contact of this file can be added.",
    alreadyThere: (count: number) =>
      `${String(count)} ${are(count)} already there.`,
    cannotAdd: (count: number) => `${String(count)} cannot be added.`,
    different: (count: number) =>
      `${contacts(count)} ${are(count)} already there with other details`,
    keep: "Keep what is in Stube",
    keepAbout: "Nothing changes for them.",
    replace: "Replace with the file",
    replaceAbout: "Details that only Stube has for them are lost.",
    differentList: "Contacts with other details",
    willLeaveOut: (count: number) => `${contacts(count)} will be left out`,
    leftOut: (count: number) =>
      `${contacts(count)} ${count === 1 ? "was" : "were"} left out`,
    filled: (count: number) =>
      `${contacts(count)} had an incomplete name, which Stube filled in`,
    converted: (count: number) =>
      `${contacts(count)} in another version of the file format ${are(count)} converted. Every detail is kept.`,
    unnamed: "Without a name",
    /** Where in the file a contact begins, after what is to say about it. */
    line: (why: string, line: number) => `${why} · line ${String(line)}`,
    andMore: (count: number) => `And ${String(count)} more.`,
    add: (count: number) => `Add ${contacts(count)}`,
    replaceSome: (count: number) => `Replace ${contacts(count)}`,
    addAndReplace: (added: number, replaced: number) =>
      `Add ${String(added)} and replace ${String(replaced)}`,
    /** What an import did. */
    result: {
      all: (count: number, book: string) =>
        `${contacts(count)} of this file ${are(count)} in ${book} now.`,
      added: (count: number) => `${String(count)} added`,
      replaced: (count: number) => `${String(count)} replaced`,
      unchanged: (count: number) => `${String(count)} already there`,
      kept: (count: number) =>
        `${String(count)} already there with other details, and kept`,
      show: "Show contacts",
    },
    signedOut: `You are signed out, so nothing can be imported here. ${signIn}`,
    checkFailed:
      "The file could not be checked. Nothing was added. Check your connection and try again.",
    unreadable: "This file cannot be read. Choose it again.",
    unknown:
      "The server did not answer, so it is not known whether the contacts were added. Try again: contacts that were added already are not added twice.",
    failed: "The import failed, and nothing was added. Try again.",
    /** What to say for an answer that refuses the file for this address book. */
    refusals: (book: string) => ({
      400: "This is not a contacts file, or it did not arrive completely. Choose a file that ends in .vcf.",
      404: "This address book is not there any more.",
      413: "This file is too large. Stube reads at most 64 MiB and 10,000 contacts at a time. Save your contacts in smaller parts and import each of them.",
      429: "The server is busy with other imports. Wait a moment and try again.",
      507: `${book} has room for 10,000 contacts, and this file has more than fit. Nothing was added.`,
    }),
    /** Why the report names a contact, by the server's word for it. */
    reasons: {
      too_large: "Larger than 1 MiB",
      too_many_lines: "Longer than 5,000 lines",
      unfinished: "A part of it is missing",
      nested: "Another contact is inside it",
      version: "Its format is unknown",
      characters: "Its letters cannot be read for certain",
      no_name: "It has no name, company, email or number",
      unreadable: "One of its lines cannot be read",
      repeated: "It is in the file more than once",
      from_name: "From the other parts of the name",
      from_company: "From the company",
      from_email: "From the email address",
      from_phone: "From the phone number",
      different: "Not the same as in Stube",
    },
    otherReason: "It cannot be read",
  },
};
