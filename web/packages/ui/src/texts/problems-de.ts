import type { ServerProblems } from "./problems.ts";

/** What the server says, in German with "du". */
export const du: ServerProblems = {
  known: {
    unauthenticated: {
      title: "Du bist nicht mehr angemeldet",
      detail: "Melde dich an und versuche es noch einmal.",
    },
    "step-up-required": {
      title: "Bestätige zuerst, dass du es bist",
      detail: "Melde dich noch einmal an und versuche es dann erneut.",
    },
    "precondition-failed": {
      title: "Das wurde inzwischen geändert",
      detail:
        "Jemand hat das inzwischen geändert. Sieh es dir an und versuche es noch einmal.",
    },
    "rate-limited": {
      title: "Zu oft versucht",
      detail: "Warte einen Moment und versuche es dann noch einmal.",
    },
    "not-ready": {
      title: "Stube startet noch",
      detail: "Versuche es in einer Minute noch einmal.",
    },
    "blobs:storage-unavailable": {
      title: "Der Speicher ist nicht verfügbar",
      detail:
        "Der Speicher ist gerade nicht verfügbar. Versuche es später noch einmal.",
    },
    internal: {
      title: "Auf dem Server ist etwas schiefgegangen",
      detail:
        "Auf dem Server ist etwas schiefgegangen. Versuche es später noch einmal.",
    },
    forbidden: { title: "Das darfst du nicht" },
    "not-found": { title: "Das wurde nicht gefunden" },
    validation: { title: "Etwas stimmt hier noch nicht" },
  },
  failed: (words) => `Das ging nicht: „${words}“`,
  says: (words) => `Der Server meldet: „${words}“`,
};

/** The same with "Sie". */
export const sie: ServerProblems = {
  ...du,
  known: {
    ...du.known,
    unauthenticated: {
      title: "Sie sind nicht mehr angemeldet",
      detail: "Melden Sie sich an und versuchen Sie es noch einmal.",
    },
    "step-up-required": {
      title: "Bestätigen Sie zuerst, dass Sie es sind",
      detail:
        "Melden Sie sich noch einmal an und versuchen Sie es dann erneut.",
    },
    forbidden: { title: "Das dürfen Sie nicht" },
    "precondition-failed": {
      title: "Das wurde inzwischen geändert",
      detail:
        "Jemand hat das inzwischen geändert. Sehen Sie es sich an und versuchen Sie es noch einmal.",
    },
    "rate-limited": {
      title: "Zu oft versucht",
      detail: "Warten Sie einen Moment und versuchen Sie es dann noch einmal.",
    },
    "not-ready": {
      title: "Stube startet noch",
      detail: "Versuchen Sie es in einer Minute noch einmal.",
    },
    "blobs:storage-unavailable": {
      title: "Der Speicher ist nicht verfügbar",
      detail:
        "Der Speicher ist gerade nicht verfügbar. Versuchen Sie es später noch einmal.",
    },
    internal: {
      title: "Auf dem Server ist etwas schiefgegangen",
      detail:
        "Auf dem Server ist etwas schiefgegangen. Versuchen Sie es später noch einmal.",
    },
  },
};
