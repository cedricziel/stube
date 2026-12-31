import type { ProblemError } from "@stube/sdk";
import { noSpaceMessage } from "@stube/upload";

const files = (count: number): string =>
  count === 1 ? "1 file" : `${String(count)} files`;

/** What the queue of uploads says, in English. */
export const upload = {
  failed: "The upload failed.",
  /** The server refused the name of a file or folder and said why, in English. */
  name: (name: string, why: string) =>
    `The name “${name}” ${why}. Rename it and add it again.`,
  folderName: (name: string, why: string) =>
    `The folder name “${name}” ${why}. Rename it and add it again.`,
  tooLarge: "The file is larger than this server takes.",
  expired: "The shared file expired. Share it to Files again.",
  gone: "The shared file is no longer available. Share it to Files again.",
  noSpace: (problem: ProblemError): string => noSpaceMessage(problem),
  /** Any other refusal, with the server's own words. */
  other: (title: string) => title,
  paused: "Uploads paused",
  pausedFor: (why: string) => `Uploads paused: ${why}`,
  uploading: (count: number) => `Uploading ${files(count)}`,
  /** An upload of a folder that had `there` of the files already. */
  outcome: (added: number, there: number) => {
    const were = there === 1 ? "was" : "were";
    return added > 0
      ? `${files(added)} added, ${String(there)} ${were} already here.`
      : `${files(there)} ${were} already here.`;
  },
};

export type UploadTexts = typeof upload;
