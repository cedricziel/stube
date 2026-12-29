/**
 * What a host does when a dialog opens over its screen. Empty until the host imports
 * `@stube/ui/layers`, so the history code stays out of the shared runtime's first load.
 */
export const layerHook: {
  /** Returns what to call once the layer has closed; `close` answers false to stay open. */
  open?: (close: () => boolean) => () => void;
} = {};
