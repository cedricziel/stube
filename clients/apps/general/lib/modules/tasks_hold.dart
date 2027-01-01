/// Carries what was typed in Tasks, and a change it still waits to send, across signing in again,
/// which replaces the whole signed-in shell. Only the same account and household get it back, once.
final class HeldTaskChange {
  ({String account, String household, Object state})? _held;
  ({String account, String household, Object? Function() read})? _page;

  /// [read] answers what the open Tasks page would lose, or null.
  void watch(String account, String household, Object? Function() read) =>
      _page = (account: account, household: household, read: read);

  /// The page of [read] is gone.
  void unwatch(Object? Function() read) {
    if (_page?.read == read) _page = null;
  }

  /// Keeps it, as the person goes to sign in again. Without a page, what was kept stays.
  void keep() {
    final page = _page;
    if (page == null) return;
    final state = page.read();
    _held = state == null
        ? null
        : (account: page.account, household: page.household, state: state);
  }

  /// What was kept for this [account] and [household]; it is handed out once.
  Object? take(String account, String household) {
    final held = _held;
    if (held == null || held.account != account) return null;
    _held = null;
    return held.household == household ? held.state : null;
  }

  /// Drops what was kept unless it is [account]'s: nobody else gets it, nor does a later sign-in
  /// after somebody else's.
  void signedIn(String account) {
    if (_held?.account != account) _held = null;
  }

  /// Drops what was kept, as a sign-in that ends or is signed out keeps nothing.
  void drop() => _held = null;
}
