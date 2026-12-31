import { windowTexts } from "./context.ts";
import { handed, type HandedTexts } from "./handed-en.ts";

/** What a shared link and files shared into Files say. Call it while a component starts. */
export const handedTexts = (): HandedTexts => windowTexts()?.handed ?? handed;
