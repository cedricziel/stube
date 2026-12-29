/** What Settings reads and writes, by the names of the API document. */
import type { Schemas } from "../api.ts";

export type Me = Schemas["Me"];
/** A browser session or refresh-token grant. */
export type SessionItem = Schemas["MySignIn"];
/** `prefix` holds the value's first characters, to tell passwords apart. */
export type AppPassword = Schemas["AppPassword"];
/** With its value, which is sent only once. */
export type CreatedAppPassword = Schemas["CreatedAppPassword"];
export type AccessToken = Schemas["PersonalAccessToken"];
/** With its value, which is sent only once. */
export type CreatedAccessToken = Schemas["CreatedPersonalAccessToken"];
export type MyHousehold = Schemas["MyHousehold"];
