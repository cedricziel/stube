/** Fixture module `alpha`: several windows, drags `alpha/item`, accepts `beta/*`. */
import type { ModuleContext, MountHandle } from "@stube/sdk";
import { mountFixture } from "@stube/e2e-shared";

export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  return mountFixture(el, ctx, {
    module: "alpha",
    accepts: "beta",
    items: [
      "019a0000-0000-7000-8000-000000000a01",
      "019a0000-0000-7000-8000-000000000a02",
      "019a0000-0000-7000-8000-000000000a03",
    ],
  });
}
