import Tesseract from "tesseract.js-core/tesseract-core-lstm.js";
import program from "tesseract.js-core/tesseract-core-lstm.wasm?url&inline";
import english from "@tesseract.js-data/eng/4.0.0_best_int/eng.traineddata.gz?url&inline";

const scope = self as unknown as {
  onmessage: (event: MessageEvent<File>) => Promise<void>;
  postMessage(text: string): void;
};

/** The bytes of an inlined file, which a build compresses. */
async function unpacked(url: string): Promise<Uint8Array> {
  const { body, headers } = await fetch(url);
  if (!body) throw new Error("Missing text recognition data");
  return new Uint8Array(
    await new Response(
      headers.get("content-type") === "application/wasm"
        ? body
        : body.pipeThrough(new DecompressionStream("gzip")),
    ).arrayBuffer(),
  );
}

scope.onmessage = async ({ data }) => {
  try {
    const engine = await Tesseract({
      wasmBinary: await unpacked(program),
      print: () => undefined,
      printErr: () => undefined,
    });
    engine.FS.writeFile("/eng.traineddata", await unpacked(english));
    engine.FS.writeFile("/input", new Uint8Array(await data.arrayBuffer()));
    const api = new engine.TessBaseAPI();
    if (api.Init(null, "eng", 1, null) !== 0 || api.SetImageFile(1, 0) === 1)
      throw new Error("Cannot read scan");
    api.Recognize(null);
    scope.postMessage(api.GetUTF8Text().trim());
  } catch {
    scope.postMessage("");
  }
};
