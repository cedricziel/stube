import type { Upload } from "./submission.ts";

/** How long a file may stand still, as the server allows. */
const STALL = 60_000;
/**
 * How long the answer may take once the browser has handed on every byte. They may still
 * be on their way, so a small file on a dead connection waits this long.
 */
const STORING = 600_000;

/**
 * `fetch` cannot say how much of a body has left, so uploads use XHR. Unlike the
 * page's other requests it cannot leave the visitor's cookies out; the submission
 * route takes the link's bearer alone and never reads them.
 */
export const uploadWithProgress: Upload = (url, init, progress) =>
  new Promise((resolve, reject) => {
    const request = new XMLHttpRequest();
    // eslint-disable-next-line stube/generated-client -- fetch cannot report upload progress
    request.open("POST", url);
    for (const [name, value] of Object.entries(init.headers))
      request.setRequestHeader(name, value);
    const start = Date.now();
    request.timeout = STALL;
    request.upload.onprogress = ({ loaded, total }) => {
      // Counted from the start of the request, so every sign of life moves it on.
      request.timeout = Date.now() - start + (loaded < total ? STALL : STORING);
      progress(loaded);
    };
    request.onloadend = () => {
      const { status } = request;
      if (status)
        resolve(
          new Response(request.responseText || null, {
            status,
            headers: {
              "retry-after": request.getResponseHeader("retry-after") ?? "",
            },
          }),
        );
      else reject(new Error());
    };
    request.send(init.body);
  });
