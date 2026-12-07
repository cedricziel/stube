/** Hands `url` to the browser as a download named `name`. */
export function saveUrl(url: string, name: string): void {
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
}

/** Downloads `blob` as `name` and frees its URL afterwards. */
export function saveBlob(blob: Blob, name: string): void {
  const url = URL.createObjectURL(blob);
  saveUrl(url, name);
  setTimeout(() => {
    URL.revokeObjectURL(url);
  }, 0);
}
