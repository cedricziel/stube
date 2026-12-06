/**
 * Fixture module `beta`: one window, drags `beta/item`, accepts `alpha/*`, and has a
 * `mini-player` background surface the window starts and stops.
 */
import type {
  BackgroundMount,
  ModuleContext,
  MountHandle,
} from "@stube/sdk";
import { mountFixture } from "@stube/e2e-shared";

export function mount(el: HTMLElement, ctx: ModuleContext): MountHandle {
  return mountFixture(el, ctx, {
    module: "beta",
    accepts: "alpha",
    items: [
      "019a0000-0000-7000-8000-000000000b01",
      "019a0000-0000-7000-8000-000000000b02",
      "019a0000-0000-7000-8000-000000000b03",
    ],
    extra(root, ctx) {
      const play = document.createElement("button");
      play.type = "button";
      play.dataset["testid"] = "play";
      play.textContent = "Play";
      play.addEventListener("click", () => {
        void ctx.background.start("player", { track: "beta item 1" });
      });
      const stop = document.createElement("button");
      stop.type = "button";
      stop.dataset["testid"] = "stop";
      stop.textContent = "Stop";
      stop.addEventListener("click", () => { ctx.background.stop("player"); });
      root.append(play, stop);
    },
  });
}

export const backgrounds: Record<string, BackgroundMount> = {
  player(el, ctx) {
    const now = document.createElement("p");
    now.dataset["testid"] = "mini-player";
    now.textContent = "Nothing playing";
    const off = ctx.surface.onInput((input) => {
      const track = (input as { track?: unknown } | undefined)?.track;
      if (typeof track === "string") now.textContent = `Playing ${track}`;
    });
    el.append(now);
    return {
      unmount() {
        off();
        now.remove();
      },
    };
  },
};
