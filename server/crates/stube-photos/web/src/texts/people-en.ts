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
    description: "Stube looks for faces in the photos of your household. The people it finds appear here.",
  },
  off: {
    title: "Face recognition is off",
    description: "An admin of the household can turn it on in System → Search. Stube then finds the people in your photos.",
  },
  back: "Back to People",
  addName: "Add name",
  rename: "Rename",
  name: {
    label: "Name",
    audience: "Everyone in the household who sees a photo of this person sees the name too.",
    missing: "Enter a name",
    long: (most: number): string => `Use at most ${String(most)} characters`,
    unusable: "This name cannot be used. Try another one.",
    cancel: "Cancel",
    save: "Save",
    changed: "Somebody changed this person in the meantime. Check the name and save again.",
    gone: "This person isn't here any more.",
    failed: "The name could not be saved. Try again.",
  },
};

export type PeopleTexts = typeof peopleEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const peopleTexts = (): PeopleTexts => photosTexts().people ?? peopleEn;
