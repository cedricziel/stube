/** A silent mono 8-bit WAV. */
export function silence(seconds: number): string {
  const samples = Math.round(8000 * seconds);
  const view = new DataView(new ArrayBuffer(44 + samples));
  const text = (at: number, value: string) => {
    new Uint8Array(view.buffer).set(new TextEncoder().encode(value), at);
  };
  text(0, "RIFF");
  view.setUint32(4, 36 + samples, true);
  text(8, "WAVEfmt ");
  for (const [at, value] of [
    [16, 16],
    [24, 8000],
    [28, 8000],
  ] as const)
    view.setUint32(at, value, true);
  for (const [at, value] of [
    [20, 1],
    [22, 1],
    [32, 1],
    [34, 8],
  ] as const)
    view.setUint16(at, value, true);
  text(36, "data");
  view.setUint32(40, samples, true);
  new Uint8Array(view.buffer, 44).fill(128);
  return URL.createObjectURL(new Blob([view], { type: "audio/wav" }));
}
