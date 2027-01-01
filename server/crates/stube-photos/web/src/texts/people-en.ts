/** The texts of the People screen and of one person's page, fetched with them. */
import { photosTexts } from "./index.ts";

export const peopleEn = {
  title: "People",
  loading: "Loading people",
  failed: "The people could not be loaded",
  moreFailed: "More people could not be loaded.",
  /** In place of a name that nobody has given yet. */
  unnamed: "Who is this?",
  /** While the name is not known, or when the person is gone. */
  person: "Person",
  none: {
    title: "No people yet",
    description:
      "Stube looks for faces in the photos of your household. The people it finds appear here.",
  },
  off: {
    title: "Face recognition is off",
    description:
      "An admin of the household can turn it on in System → Search. Stube then finds the people in your photos.",
  },
  back: "Back to People",
  addName: "Add name",
  rename: "Rename",
  more: "More actions",
  /** Under the name of somebody who is left out otherwise. */
  hidden: "Hidden",
  showHidden: "Show hidden people",
  leaveOutHidden: "Leave out hidden people",
  nobodyHidden: "Nobody is hidden",
  allHidden: "Everybody is hidden",
  close: "Close",
  hide: {
    action: "Hide person",
    title: "Hide this person?",
    about:
      "Stube leaves them out of People for everyone in the household. The photos stay in the library. “Show hidden people” in People finds them again.",
    confirm: "Hide",
    done: "The person is hidden",
  },
  show: {
    action: "Show in People again",
    title: "Show this person again?",
    about:
      "People then shows them again for everyone in the household who sees a photo of them.",
    confirm: "Show again",
    done: "The person is shown in People again",
  },
  notThem: {
    title: (photos: number): string =>
      photos === 1
        ? "Is this somebody else?"
        : `Do these ${String(photos)} photos show somebody else?`,
    about: (photos: number): string =>
      photos === 1
        ? "Stube takes this photo off the page for everyone in the household and does not put it back. It stays in the library."
        : "Stube takes these photos off the page for everyone in the household and does not put them back. They stay in the library.",
    confirm: "Take off this page",
    again: "Try again",
    cancel: "Cancel",
    done: (photos: number): string =>
      photos === 1
        ? "1 photo taken off this person"
        : `${String(photos)} photos taken off this person`,
    failed: "That did not work. Try again.",
  },
  same: {
    action: "Same person as…",
    title: "Who is the same person?",
    about:
      "Choose somebody who is the same person. Stube then shows all their photos on one page.",
    nobody: "There is nobody else yet.",
    question: "Are they the same person?",
    /** Who stays keeps the name, or takes the other one's. */
    detail: (name: string | null, other: string | null): string => {
      const who = name ?? other;
      const lost =
        name !== null && other !== null && name !== other
          ? ` The name ${other} goes away.`
          : "";
      return `All photos are then shown ${who === null ? "on one page" : `as ${who}`}, for everyone in the household.${lost} This cannot be undone.`;
    },
    back: "Back",
    confirm: "Make one person",
    gone: "One of them isn't here any more.",
    failed: "That did not work. Try again.",
  },
  /** Naming and correcting people from a photo. */
  faces: {
    heading: "In this photo",
    /** For a screen reader, as several faces may have no name; counted from 1. */
    place: (place: number): string =>
      `Who is this? Face ${String(place)} from the left`,
    without: (faces: number): string =>
      faces === 1
        ? "1 face has no name"
        : `${String(faces)} faces have no name`,
    photos: "Show photos",
    somebodyElse: "Somebody else",
    known: "People with a name",
    everywhere:
      "All photos that Stube found of this person get the name, for everyone in the household who sees them.",
    onlyHere:
      "Only this face changes. Everyone in the household who sees the photo sees the name too.",
    joins: (name: string): string =>
      `All photos of this person are then shown as ${name}, for everyone in the household. This cannot be undone.`,
    exists: (name: string): string =>
      `There is already somebody called ${name}. Choose them below, or save again to add somebody else with this name.`,
    already: (name: string): string =>
      `This face already belongs to ${name}. Save again to add somebody else with this name.`,
    nobody: (name: string): string => `Not ${name}, I don't know who`,
    saved: (name: string): string => `Saved as ${name}`,
    taken: (name: string): string => `No longer shown as ${name}`,
    gone: "This has changed in the meantime. Close this and look again.",
    denied: "You can't change people in this household.",
    failed: "That did not work. Try again.",
  },
  name: {
    label: "Name",
    audience:
      "Everyone in the household who sees a photo of this person sees the name too.",
    missing: "Enter a name",
    long: (most: number): string => `Use at most ${String(most)} characters`,
    unusable: "This name cannot be used. Try another one.",
    cancel: "Cancel",
    save: "Save",
    /** With the name that somebody else gave; `null` when the name is the same or gone. */
    changed: (now: string | null): string =>
      now === null
        ? "Somebody changed this person in the meantime. Save again to use this name."
        : `Somebody changed this person in the meantime, who is now called ${now}. Save again to replace that name.`,
    gone: "This person isn't here any more.",
    failed: "The name could not be saved. Try again.",
  },
};

export type PeopleTexts = typeof peopleEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const peopleTexts = (): PeopleTexts => photosTexts().people ?? peopleEn;
