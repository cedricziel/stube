/// The longest a `Retry-After` is honored for one request; a server asking for more is read as
/// asking for this, so no timer or deadline outlives it.
const photosSearchRetryAfterCap = Duration(minutes: 10);

/// A server's `Retry-After` as a wait this app will actually apply to one request.
///
/// Null stays null (no wait asked). A zero, negative or otherwise unusable value is no wait, and
/// anything above [cap] (by default [photosSearchRetryAfterCap]) is the cap, so the result is
/// always within `[Duration.zero, cap]` and adding it to a clock cannot overflow.
///
/// Only the search screen applies this. The Library's own thumbnails keep the server's wait as
/// it is.
///
/// Known limit: `StubeProblem` reads the header with `Duration(seconds: n)`, which can wrap for
/// an absurd `n` before it gets here. That parser belongs to the shared API runtime and is not
/// changed by the search screen; hardening it is separate work.
Duration? clampRetryAfter(
  Duration? asked, {
  Duration cap = photosSearchRetryAfterCap,
}) {
  if (asked == null) return null;
  if (asked <= Duration.zero) return Duration.zero;
  if (asked > cap) return cap;
  return asked;
}
