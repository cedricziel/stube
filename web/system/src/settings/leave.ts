/** Leaves Stube's desktop for `url` in the same tab. */
export const leaveFor = (url: string): void => {
  location.assign(url);
};
