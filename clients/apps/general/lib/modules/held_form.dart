/// Carries what a module's open form holds across signing in again, which replaces the whole
/// signed-in shell. Kept in memory only; only the same account and household get it back, once.
final class HeldForm {
  ({String account, String household, Object state})? _held;
  ({String account, String household, Object? Function() read})? _page;

  /// [read] answers what the open page would lose, or null.
  void watch(String account, String household, Object? Function() read) =>
      _page = (account: account, household: household, read: read);

  /// The page of [read] is gone.
  void unwatch(Object? Function() read) {
    if (_page?.read == read) _page = null;
  }

  /// Keeps it, as the person goes to sign in again. Without anything to read, what was kept
  /// before and not yet taken stays.
  void keep() {
    final page = _page;
    final state = page?.read();
    if (page == null || state == null) return;
    _held = (account: page.account, household: page.household, state: state);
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
