import 'import_composition.dart' show ImportSessionStamp;
import 'import_queue.dart' show AccountScope;

/// The import binding of the signed-in session the app shows (photos-share-import 4.4c): the
/// [ImportSessionStamp] a viewer of the import queue answers for, made from what the session's
/// token says now and nothing else.
///
/// The household is the one the access token is bound to; there is no record fallback and no
/// refresh, so a blank household, a signed-out or a revoked token (whose household is gone) is
/// no binding at all. The token generation is the app's own counter: it moves whenever the
/// session object or its household is not the one last seen, so a household switch or a replaced
/// session is another binding even though the token carries no counter.
///
/// Neither number is a claim the server made. The server's ACL epoch is not available to the app
/// (no endpoint or token claim carries it to a client), so the viewer's [ImportSessionStamp.aclEpoch]
/// is the constant 0, "unavailable", and its token generation a local counter. They only tell
/// bindings of this process apart; they prove nothing about what the household may see, and the
/// viewer must never be read as an authorization decision. A host that has real values passes its
/// own stamp (`AppRoot.importStamp`, the test seam); nothing in the app does yet.
///
/// One instance follows one shown session at a time; asking about another session moves the
/// generation, so a binding is never reused for a different one.
final class ImportBinding {
  Object? _session;
  String? _household;
  int _generation = 0;

  /// The binding of [session] (any object that is the same for the session's lifetime) in
  /// [scope] with the token's [household], or null when it has none.
  ImportSessionStamp? stamp({
    required Object session,
    required AccountScope scope,
    required String? household,
  }) {
    final hh = household?.trim();
    if (hh == null || hh.isEmpty) {
      // The binding ended: what comes back later is another one.
      _session = null;
      _household = null;
      return null;
    }
    if (!identical(_session, session) || _household != hh) {
      _session = session;
      _household = hh;
      _generation++;
    }
    return ImportSessionStamp(
      scope: scope,
      household: hh,
      tokenGeneration: _generation,
      aclEpoch: 0,
    );
  }
}
