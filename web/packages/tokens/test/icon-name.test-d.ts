import { describe, expectTypeOf, it } from "vitest";
import { ICON_NAMES, type IconName } from "../dist/icons.ts";

describe("IconName", () => {
  it("unknown_name_is_type_error", () => {
    expectTypeOf<"files">().toExtend<IconName>();
    // @ts-expect-error: not in the icon registry
    const unknown: IconName = "music-note";
    expectTypeOf(unknown).toEqualTypeOf<IconName>();
    expectTypeOf(ICON_NAMES).items.toEqualTypeOf<IconName>();
  });
});
