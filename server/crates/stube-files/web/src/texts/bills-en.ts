import type { ProblemError } from "@stube/sdk";
import { upload } from "./upload-en.ts";

/** Bills that only this person can read, in English. */
export const bills = {
  title: "Private bills",
  about:
    "Keep bill text on this device. Only choose a dedicated age key if you trust this Stube installation.",
  close: "Close",
  key: "Bill key",
  makeKey: "Create a bill key",
  /** Before the key is made. */
  keyAbout:
    "Only download to a private, unsynced location. Anyone with this key and your files can read your bills. Back it up separately.",
  downloadKey: "Download new private key",
  keyMade: "Choose the downloaded key to use it.",
  keyFailed: "Could not create a bill key on this device.",
  importScan: "Import scan",
  savedIn: (folder: string) => `Saved in Home/${folder}`,
  phrase: "Printed phrase",
  find: "Find on this device",
  incomplete: "Search incomplete. Some bills could not be read.",
  none: "No matches in readable bills.",
  unread: "Could not read the bill. Check your key and Home access.",
  /** `action` is the text of the button, which a person may say to press it. */
  of: (action: string, supplier: string) => `${action} for ${supplier}`,
  download: "Export original",
  save: "Save encrypted original",
  saved: "Encrypted original saved.",
  notSaved: "Save cancelled.",
  /** An app can hand the readable photo to another app. */
  share: "Export decrypted original",
  shareAbout:
    "The decrypted photo may include your location. Choose a private destination in the share sheet.",
  notShared: "Export cancelled.",
  shareFailed: "Could not open the system share sheet. Try again.",
  /** Adding the photo of one bill. */
  scan: {
    photo: "Bill photo",
    /** The device recognizes English words only. */
    about:
      "Use a JPEG or PNG up to 20 MiB. Read English text locally or enter it below.",
    tooLarge: "Choose a photo up to 20 MiB.",
    recognize: "Recognize on this device",
    stop: "Cancel recognition",
    nothing:
      "No text recognized. Try a clearer image or enter the words yourself.",
    text: "Recognized text",
    review: "Review on this device",
    supplier: "Supplier",
    encrypted:
      "Only the encrypted photo and text go to Home. Keep a backup of your key.",
    save: "Confirm and save encrypted bill",
    part: (folder: string) =>
      `Check Home/${folder} for an incomplete upload. Saving again creates a new folder.`,
    full: (problem: ProblemError): string => upload.noSpace(problem),
    failed: "Check the image, key and access to a private Home.",
    back: "Back",
  },
};

export type BillsTexts = typeof bills;
