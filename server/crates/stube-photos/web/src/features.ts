/**
 * What this build offers before the server can answer it. `sharing` offers "Share" on an owned
 * album, which needs the server to accept `photos/album` in `POST /api/v1/shares`. Tests set it
 * for their own run.
 */
export const features = { sharing: true };
