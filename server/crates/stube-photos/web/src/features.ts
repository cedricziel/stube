/**
 * What this build offers before the server can answer it. Sharing an album needs the server to
 * accept `photos/album` in `POST /api/v1/shares` (photos-family-albums group 5); until that is on
 * main, "Share" would answer 404, so it is not offered. The change that switches sharing on sets
 * `sharing` to true. Tests set it for their own run.
 */
export const features = { sharing: false };
