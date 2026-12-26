import Tesseract from "tesseract.js-core/tesseract-core-lstm.wasm.js";
import english from "@tesseract.js-data/eng/4.0.0_best_int/eng.traineddata.gz?url&inline";

const scope = self as unknown as {
  onmessage: (event: MessageEvent<File>) => Promise<void>;
  postMessage(text: string): void;
};

scope.onmessage = async ({ data }) => {
  try {
    const engine = await Tesseract({
      print: () => undefined,
      printErr: () => undefined,
    });
    const model = (await fetch(english)).body;
    if (!model) throw new Error("Missing English language data");
    const language = await new Response(
      model.pipeThrough(new DecompressionStream("gzip")),
    ).arrayBuffer();
    engine.FS.writeFile("/eng.traineddata", new Uint8Array(language));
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
