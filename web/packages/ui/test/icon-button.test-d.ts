import { describe, expectTypeOf, it } from "vitest";
import type { IconButtonProps } from "../src/index.ts";

describe("IconButton props", () => {
  it("label_is_required", () => {
    expectTypeOf<IconButtonProps>()
      .toHaveProperty("label")
      .toEqualTypeOf<string>();
    // @ts-expect-error: an icon-only button needs an accessible name
    const props: IconButtonProps = { icon: "close" };
    // @ts-expect-error: only names from the shared icon set
    const unknown: IconButtonProps = { label: "Close", icon: "x-mark" };
    expectTypeOf([props, unknown]).toBeArray();
  });

  it("a_handler_that_the_tooltip_would_replace_is_refused", () => {
    const props: IconButtonProps = {
      label: "Close",
      icon: "close",
      // @ts-expect-error: the tooltip opens on focus itself
      onfocus: () => undefined,
    };
    expectTypeOf(props).toBeObject();
  });
});
