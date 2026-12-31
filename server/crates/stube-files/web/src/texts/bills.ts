import { windowTexts } from "./context.ts";
import { bills, type BillsTexts } from "./bills-en.ts";

/** What private bills say. Call it while a component starts. */
export const billsTexts = (): BillsTexts => windowTexts()?.bills ?? bills;
