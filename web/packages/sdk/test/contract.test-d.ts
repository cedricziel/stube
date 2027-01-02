import { describe, expectTypeOf, it } from "vitest";
import {
  CONTRACT_VERSION,
  type BackgroundContext,
  type ModuleBundle,
  type Intent,
  type ModuleContext,
  type UploadClaim,
  type MountHandle,
  type Playing,
  type WindowHandle,
} from "@stube/sdk";

describe("web contract", () => {
  it("module_context_exposes_window_handle", () => {
    expectTypeOf<ModuleContext["window"]>().toEqualTypeOf<WindowHandle>();
    expectTypeOf<WindowHandle["setTitle"]>().toEqualTypeOf<
      (title: string) => void
    >();
    expectTypeOf<ModuleContext["session"]["kind"]>().toEqualTypeOf<
      "user" | "link"
    >();
    expectTypeOf<
      ModuleContext["dnd"]["pointerDrag"]
    >().toEqualTypeOf<boolean>();
    expectTypeOf<ModuleContext["api"]["mediaUrl"]>().toEqualTypeOf<
      (path: string) => string
    >();
  });

  it("background_context_has_no_window", () => {
    expectTypeOf<BackgroundContext>().not.toHaveProperty("window");
    expectTypeOf<
      BackgroundContext["surface"]["slot"]
    >().toEqualTypeOf<"mini-player">();
  });

  it("on_before_close_accepts_async_guard", () => {
    expectTypeOf(async () => Promise.resolve(false)).toExtend<
      Parameters<WindowHandle["onBeforeClose"]>[0]
    >();
  });

  it("contract_version_is_string", () => {
    expectTypeOf<typeof CONTRACT_VERSION>().toEqualTypeOf<"1.7.0">();
    expectTypeOf<typeof CONTRACT_VERSION>().toExtend<string>();
    expectTypeOf<ModuleContext["contractVersion"]>().toEqualTypeOf<string>();
  });

  it("save_is_an_optional_id_only_member", () => {
    expectTypeOf<ModuleContext["objects"]>().toHaveProperty("save");
    expectTypeOf<
      NonNullable<ModuleContext["objects"]["save"]>
    >().returns.resolves.toEqualTypeOf<{ readonly saved: boolean }>();
    expectTypeOf<ModuleContext["objects"]>().toExtend<{
      open: unknown;
      resolve: unknown;
    }>();
    expectTypeOf<{
      open: ModuleContext["objects"]["open"];
      resolve: ModuleContext["objects"]["resolve"];
    }>().toExtend<ModuleContext["objects"]>();
  });

  it("save_text_is_an_optional_csv_member", () => {
    expectTypeOf<ModuleContext["objects"]>().toHaveProperty("saveText");
    expectTypeOf<NonNullable<ModuleContext["objects"]["saveText"]>>()
      .parameter(0)
      .toEqualTypeOf<{
        readonly name: string;
        readonly type: "text/csv";
        text(): Promise<string>;
      }>();
    expectTypeOf<
      NonNullable<ModuleContext["objects"]["saveText"]>
    >().returns.resolves.toEqualTypeOf<{ readonly saved: boolean }>();
  });

  it("set_playing_is_an_optional_window_member", () => {
    expectTypeOf<WindowHandle>().toHaveProperty("setPlaying");
    expectTypeOf<NonNullable<WindowHandle["setPlaying"]>>()
      .parameter(0)
      .toEqualTypeOf<Playing | null>();
    expectTypeOf<Omit<WindowHandle, "setPlaying">>().toExtend<WindowHandle>();
  });

  it("progress_accepts_null_to_end", () => {
    expectTypeOf<ModuleContext["progress"]>().parameter(1).toEqualTypeOf<{
      label: string;
      done: number;
      total: number | null;
    } | null>();
  });

  it("bundle_entry_mounts_into_element", () => {
    expectTypeOf<ModuleBundle["mount"]>().toEqualTypeOf<
      (
        el: HTMLElement,
        ctx: ModuleContext,
      ) => MountHandle | Promise<MountHandle>
    >();
  });

  it("share_uploads_are_an_optional_readonly_claim_list", () => {
    type Share = Extract<Intent, { kind: "share" }>;
    expectTypeOf<Share["uploads"]>().toEqualTypeOf<
      readonly UploadClaim[] | undefined
    >();
    expectTypeOf<Share["files"]>().toEqualTypeOf<readonly File[] | undefined>();
    expectTypeOf<keyof UploadClaim>().toEqualTypeOf<
      "name" | "type" | "blake3" | "size" | "claimExpiresAt"
    >();
    expectTypeOf<{ kind: "share"; files: File[] }>().toExtend<Intent>();
  });
});
