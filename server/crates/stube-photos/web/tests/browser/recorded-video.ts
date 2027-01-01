/** A half-second WebM recorded from a canvas, so the page plays a real video without a fixture file. */
export async function recordedVideo(): Promise<string> {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const paint = canvas.getContext("2d");
  if (!paint) throw new Error("expected a canvas to draw on");
  const recorder = new MediaRecorder(canvas.captureStream(10), {
    mimeType: "video/webm",
  });
  const chunks: Blob[] = [];
  recorder.ondataavailable = (event) => chunks.push(event.data);
  const stopped = new Promise<void>((resolve) => {
    recorder.onstop = () => {
      resolve();
    };
  });
  recorder.start();
  for (let step = 0; step < 5; step++) {
    paint.fillStyle = `hsl(${String(step * 60)} 80% 50%)`;
    paint.fillRect(0, 0, 64, 64);
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
  recorder.stop();
  await stopped;
  return URL.createObjectURL(new Blob(chunks, { type: "video/webm" }));
}
