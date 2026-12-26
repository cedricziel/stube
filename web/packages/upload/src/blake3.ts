/** BLAKE3 of a blob's bytes, read as a stream so a large file never sits in memory whole. */
import { blake3 } from "@noble/hashes/blake3.js";
import { bytesToHex } from "@noble/hashes/utils.js";

export async function blake3Hex(
  blob: Blob,
  onRead?: (bytes: number) => void,
): Promise<string> {
  const hasher = blake3.create();
  const reader = blob.stream().getReader();
  let read = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return bytesToHex(hasher.digest());
    hasher.update(value);
    read += value.byteLength;
    onRead?.(read);
  }
}
