/** Links with which other people send files, in English. */
export const requests = {
  title: "File requests",
  done: "Done",
  link: "Upload link",
  once: "Copy this link before closing. It will only be shown once.",
  copy: "Copy upload link",
  copied: "Link copied.",
  notCopied: "Select the link and copy it manually.",
  /** The name of the folder stands between the two, in bold. */
  about: [
    "Anyone with this link can send files to ",
    ". They cannot see or download files. Each file can be up to 100 MB.",
  ],
  lasts: "Expires after",
  days: (count: number) => (count === 1 ? "1 day" : `${String(count)} days`),
  create: "Create upload link",
  notCreated:
    "Could not create a request. Check that you can edit and share this folder.",
  mine: "My active requests",
  loading: "Loading…",
  none: "No active requests.",
  unread: "Could not load earlier requests. Reopen File requests to try again.",
  /** `reference`: the last letters of its ID. */
  request: (reference: string) => `Request ${reference}`,
  until: (day: string) => `Expires ${day}`,
  end: "Revoke",
  endNamed: (reference: string, folder: string) =>
    `Revoke request ${reference} for ${folder}`,
  ended: "Request revoked. Received files are still in the folder.",
  notEnded:
    "Could not revoke this request. Reopen File requests to check its status.",
};

export type RequestsTexts = typeof requests;
