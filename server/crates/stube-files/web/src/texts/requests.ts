import { windowTexts } from "./context.ts";
import { requests, type RequestsTexts } from "./requests-en.ts";

/** What file requests say. Call it while a component starts. */
export const requestsTexts = (): RequestsTexts =>
  windowTexts()?.requests ?? requests;
