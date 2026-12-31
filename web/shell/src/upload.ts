import type { Upload } from "./submission.ts";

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
    request.upload.onprogress = (event) => {
      progress(event.loaded);
    };
    request.onload = () => {
      const wait = request.getResponseHeader("retry-after");
      resolve(
        new Response(request.responseText || null, {
          status: request.status,
          headers: wait ? { "retry-after": wait } : {},
        }),
      );
    };
    request.onerror = () => {
      reject(new Error("The upload did not get through"));
    };
    request.send(init.body);
  });
