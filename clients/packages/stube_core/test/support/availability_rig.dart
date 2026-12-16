import 'dart:async';

import 'package:fake_async/fake_async.dart';
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart';

import 'discovery_wire.dart';

const hostX = 'https://x.example';
const hostY = 'https://y.example';
final t0 = DateTime.utc(2026);

Map<String, Object?> docOf(
  String origin, [
  Map<String, Object?> extra = const {},
]) => doc(
  publicUrl: origin,
  link: '$origin/.well-known/openid-configuration',
  extra: extra,
);

/// g01's [Wire] double, which also answers the plain (non-abortable) requests of `add` and
/// `confirmSwitch`.
class RigWire extends Wire {
  RigWire(super.handler);

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    if (request is http.Abortable) {
      return super.send(request);
    }
    sent.add(request);
    return handler(request);
  }
}

/// What one caller received: [count] shows "exactly once".
class Outcome {
  DiscoveryResult? result;
  var count = 0;
}

/// A coordinator over the real [ServerRegistry] and a [Wire], on a fake clock.
///
/// Requests wait in [held] until the test answers them, unless [respond] answers at once.
class Rig {
  Rig(this.async) {
    registry = ServerRegistry.release(
      httpClient: wire,
      storage: InMemoryServerStorage([
        for (final o in [hostX, hostY]) server(origin: o, body: docOf(o)),
      ]),
      clock: now,
    );
    registry.load();
    async.flushMicrotasks();
    availability = DiscoveryAvailability(
      registry: registry,
      clock: now,
      storedLookup: _lookup,
    );
  }

  final FakeAsync async;
  late final RigWire wire = RigWire(_handle);
  late final ServerRegistry registry;
  late final DiscoveryAvailability availability;
  final held = <Completer<http.StreamedResponse>>[];
  final removed = <String>{};
  http.StreamedResponse Function(http.BaseRequest)? respond;
  Server? Function(Uri key)? onLookup;

  DateTime now() => t0.add(async.elapsed);
  int get requests => wire.sent.length;

  /// Every stored-server read the coordinator made, in order.
  final lookups = <Uri>[];

  Server? _lookup(Uri key) {
    lookups.add(key);
    if (onLookup != null) {
      return onLookup!(key);
    }
    return removed.contains(key.toString()) ? null : stored(key);
  }

  Server? stored(Uri key) => registry.servers
      .where((s) => ServerRegistry.normalizedOrigin(s.origin) == key)
      .firstOrNull;

  Future<http.StreamedResponse> _handle(http.BaseRequest request) {
    if (respond != null) {
      return Future.value(respond!(request));
    }
    final waiting = Completer<http.StreamedResponse>();
    held.add(waiting);
    return waiting.future;
  }

  /// Answers every request with 200 and [caps].
  void respondOk([Map<String, Object?> caps = const {}]) =>
      respond = (r) =>
          reply(200, docOf('${r.url.scheme}://${r.url.host}', caps));

  void answerOk(int i, String origin, [Map<String, Object?> caps = const {}]) =>
      held[i].complete(reply(200, docOf(origin, caps)));

  void answer(int i, int status) => held[i].complete(reply(status));

  Outcome watch(Future<DiscoveryResult> future) {
    final out = Outcome();
    future.then((r) {
      out
        ..result = r
        ..count += 1;
    });
    return out;
  }

  Outcome bind(
    String origin, {
    String account = 'a',
    DiscoveryTrigger trigger = DiscoveryTrigger.launch,
  }) => watch(
    availability.bind(
      DiscoveryIdentity(origin: Uri.parse(origin), accountKey: account),
      trigger: trigger,
    ),
  );

  Outcome refresh(DiscoveryTrigger trigger) =>
      watch(availability.refresh(trigger));

  void flush() => async.flushMicrotasks();

  void advance(Duration d) {
    async.elapse(d);
    async.flushMicrotasks();
  }
}

/// Runs [body] in a fake-async zone with a fresh [Rig].
void withRig(void Function(Rig rig) body) =>
    fakeAsync((async) => body(Rig(async)));
