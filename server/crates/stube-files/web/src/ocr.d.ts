declare module "tesseract.js-core/tesseract-core-lstm.js" {
  export default function Tesseract(options: {
    wasmBinary: Uint8Array;
    print: () => void;
    printErr: () => void;
  }): Promise<{
    FS: { writeFile(path: string, bytes: Uint8Array): void };
    TessBaseAPI: new () => {
      Init(path: null, language: string, mode: number, config: null): number;
      SetImageFile(orientation: number, angle: number): number;
      Recognize(monitor: null): number;
      GetUTF8Text(): string;
    };
  }>;
}

declare module "*.wasm?url&inline" {
  const url: string;
  export default url;
}

declare module "*.traineddata.gz?url&inline" {
  const url: string;
  export default url;
}
