import { getContext, setContext } from "svelte";

const CAN_UPLOAD = Symbol("can upload");

/** Tells the screens below whether this person has somewhere to upload to. */
export const provideUploading = (can: () => boolean): void => {
  setContext(CAN_UPLOAD, can);
};

export const uploading = (): (() => boolean) =>
  getContext<(() => boolean) | undefined>(CAN_UPLOAD) ?? (() => false);
