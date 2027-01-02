/** The texts of the "Share link" dialog and of Shared links, fetched with them. */
import { photosTexts } from "./index.ts";

export const linksEn = {
  loading: "Loading links",
  none: "No shared links",
  noneMeaning: "Links you make to a photo show up here.",
  list: "Shared links",
  expires: (date: string, password: boolean): string =>
    `Expires ${date}${password ? " · Password" : ""}`,
  endOf: (title: string): string => `End link to ${title}`,
  end: "End link",
  ended: "Link ended",
  notEnded: "The link could not be ended.",
  notLoaded: "The links could not be loaded",
  checking: "Checking the photo",
  gives:
    "People with the link see and can download a smaller copy, without location or camera data.",
  noMotion: "The motion is not included.",
  pending: "A link can be made once the preview of this photo is ready.",
  unshowable: "This photo can't be shown, so it can't be shared by link.",
  forbidden: "You can't share this photo by link.",
  unchecked: "The photo could not be checked. Close this and try again.",
  close: "Close",
};

export type LinksTexts = typeof linksEn;

/** These texts for the window a component is in; call it while the component is set up. */
export const linksTexts = (): LinksTexts => photosTexts().links ?? linksEn;
