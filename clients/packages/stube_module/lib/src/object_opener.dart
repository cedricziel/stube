import 'package:http/http.dart' as http;
import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';

import 'contract.dart';
import 'module_host_registry.dart';
import 'module_routes.dart';

/// The household cannot see the object, or it does not exist; the two look
/// the same.
class ObjectNotFound implements Exception {
  /// Creates the failure for the object with global [id].
  const ObjectNotFound(this.id);

  /// The global id that was asked for.
  final String id;

  @override
  String toString() => 'ObjectNotFound($id)';
}

/// The object is visible, but no module the app can open here shows it.
class NoModuleForObject implements Exception {
  /// Creates the failure for the object with global [id].
  const NoModuleForObject(this.id);

  /// The global id that was asked for.
  final String id;

  @override
  String toString() => 'NoModuleForObject($id)';
}

/// The object is visible, but it is not a file the app can save.
class ObjectNotSavable implements Exception {
  /// Creates the failure for the object with global [id].
  const ObjectNotSavable(this.id);

  /// The global id that was asked for.
  final String id;

  @override
  String toString() => 'ObjectNotSavable($id)';
}

/// Where the app takes the person to show an object.
class ObjectTarget {
  /// Creates a target in [moduleId] at the module-qualified [route].
  ObjectTarget({required this.moduleId, required this.route}) {
    if (modulePath(moduleId, appRoute) == null) {
      throw ArgumentError.value(route, 'route', 'outside the target module');
    }
  }

  /// The module that shows the object.
  final String moduleId;

  /// The module-qualified route, `/photos/asset/<id>`.
  final String route;

  /// The route inside the app, `/app/photos/asset/<id>`.
  String get appRoute => appRouteOf(route);
}

/// Looks up the visible objects among [ids] through `POST /objects/resolve`,
/// in the server's order. An id the household cannot see is left out.
Future<List<ObjectRef>> resolveObjects(
  StubeClient client,
  List<String> ids,
) async {
  final refs = <ObjectRef>[];
  const limit = 100;
  for (var start = 0; start < ids.length; start += limit) {
    final batch = ids.skip(start).take(limit).toList();
    final result = await CoreApi(client)
        .resolveObjects(body: ResolveRequest(ids: batch));
    refs.addAll([
      for (final item in result.items)
        ObjectRef(
          id: item.id,
          type: item.type_,
          title: item.title,
          mime: item.mime,
          deepLink: item.deepLink,
        ),
    ]);
  }
  return refs;
}

/// The lookup of [resolveObjects] for one account session, in the form
/// `ModuleWebViewHost.resolveObjects` takes.
///
/// It is bound to the session's household when made. A lookup asked after
/// [isCurrent] turned false or the token moved to another household sends
/// nothing, and one that ends after that throws instead of answering, so a
/// page of the old session or household opens nothing. A refused or revoked
/// token refreshes once and ends the account through [onAuthenticationFailure],
/// as every other request of the session does.
Future<List<ObjectRef>> Function(List<String> ids) sessionObjectResolver(
  AccountSession session, {
  required http.Client httpClient,
  required bool Function() isCurrent,
  required Future<void> Function(AccountSession session)
  onAuthenticationFailure,
}) {
  final household = session.tokens.household;
  bool current() => isCurrent() && session.tokens.household == household;
  final client = StubeClient(
    baseUrl: session.server.origin,
    httpClient: httpClient,
    auth: AccountSessionAuthHandler(
      session,
      isCurrent: current,
      onAuthenticationFailure: onAuthenticationFailure,
    ),
  );
  return (ids) async {
    if (!current()) throw StateError('The session or household changed');
    final refs = await resolveObjects(client, ids);
    if (!current()) throw StateError('The session or household changed');
    return refs;
  };
}

/// Opens an object in the module that shows it (`ctx.objects.open`).
///
/// The object is resolved through the core unless the caller already holds its
/// deep link. With a media type, or for a `files/file` object, the enabled
/// module whose `open_with` matches most specifically wins, ties going to the
/// earlier module in the manifest; otherwise the module that owns the deep
/// link shows it.
class ObjectOpener {
  /// An opener over the current [hosts], looking ids up with [resolve] and
  /// handing the chosen target to [onOpen].
  ObjectOpener({
    required this.hosts,
    required this.resolve,
    required this.onOpen,
  });

  /// The current choice of host per enabled module.
  final List<ModuleHost> Function() hosts;

  /// Looks up the visible objects among the ids.
  final Future<List<ObjectRef>> Function(List<String> ids) resolve;

  /// Takes the person to the target.
  final void Function(ObjectTarget target) onOpen;

  /// Opens [ref].
  ///
  /// Throws [ObjectNotFound] when the household cannot see it, and
  /// [NoModuleForObject] when no module the app can run shows it. Nothing is
  /// opened then.
  Future<void> open(ObjectRef ref, {String? mime}) async {
    var resolved = ref;
    if (ref.deepLink == null) {
      final List<ObjectRef> found;
      try {
        found = await resolve([ref.id]);
      } on StubeProblem catch (problem) {
        if (problem.status == 400 &&
            problem.type == 'urn:stube:problem:validation') {
          throw ObjectNotFound(ref.id);
        }
        rethrow;
      }
      final match = found.where((r) => r.id == ref.id).firstOrNull;
      if (match?.deepLink == null) throw ObjectNotFound(ref.id);
      resolved = match!;
    }
    final openable = [
      for (final host in hosts())
        if (host is NativeHost || host is WebHost) host,
    ];
    final wanted =
        mime ?? (resolved.type == 'files/file' ? resolved.mime : null);
    final handler = wanted == null ? null : _handlerFor(openable, wanted);
    if (handler != null) {
      onOpen(
        ObjectTarget(
          moduleId: handler.moduleId,
          route: fillRoute(handler.route, {'id': resolved.id}),
        ),
      );
      return;
    }
    final deepLink = resolved.deepLink!;
    final owner = openable
        .where((h) => _owns(h.module.id, deepLink))
        .firstOrNull;
    if (owner == null) {
      final hidden = hosts().any(
        (h) => h is ForbiddenHost && _owns(h.module.id, deepLink),
      );
      throw hidden ? ObjectNotFound(ref.id) : NoModuleForObject(ref.id);
    }
    onOpen(ObjectTarget(moduleId: owner.module.id, route: deepLink));
  }
}

bool _owns(String moduleId, String route) =>
    route == '/$moduleId' || route.startsWith('/$moduleId/');

({String moduleId, String route})? _handlerFor(
  List<ModuleHost> hosts,
  String mime,
) {
  ({String moduleId, String route})? best;
  var bestScore = 0;
  for (final host in hosts) {
    for (final handler in host.module.surface.openWith) {
      final score = _specificity(handler.mime, mime);
      if (score > bestScore) {
        bestScore = score;
        best = (moduleId: host.module.id, route: handler.route);
      }
    }
  }
  return best;
}

/// 3 for `image/jpeg`, 2 for `image/*`, 1 for `*/*`, 0 when [pattern] does not
/// match. Media types compare without case and parameters.
int _specificity(String pattern, String mime) {
  final want = pattern.toLowerCase();
  final have = mime.split(';').first.trim().toLowerCase();
  if (want == '*/*') return 1;
  if (want.endsWith('/*')) {
    return have.startsWith(want.substring(0, want.length - 1)) ? 2 : 0;
  }
  return want == have ? 3 : 0;
}
