/// The longest a `Retry-After` is honored for one request; a server asking for more is read as
/// asking for this, so no timer or deadline outlives it.
const photosSearchRetryAfterCap = Duration(minutes: 10);

/// A server's `Retry-After` as a wait this app will actually apply to one request.
///
/// Null stays null (no wait asked). A zero, negative or otherwise unusable value is no wait, and
/// anything above [photosSearchRetryAfterCap] is the cap, so the result is always within
/// `[Duration.zero, photosSearchRetryAfterCap]` and adding it to a clock cannot overflow.
Duration? clampRetryAfter(Duration? asked) {
  if (asked == null) return null;
  if (asked <= Duration.zero) return Duration.zero;
  if (asked > photosSearchRetryAfterCap) return photosSearchRetryAfterCap;
  return asked;
}
