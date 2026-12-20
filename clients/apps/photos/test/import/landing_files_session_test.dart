import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:photos/import/landing_folder.dart';

import 'landing_files_support.dart';

// The adapter the app builds, `SdkLandingFiles.forSession`: both SDK clients
// are made inside it, over one session and one guard.
void main() {
  late Landing t;
  setUp(() async => t = await Landing.open());
  tearDown(() => t.close());

  test('every request of both clients is the one session\'s', () async {
    final origins = <String>{};
    final over = _Recording(t.wire.client, origins);

    final outcome = await LandingFolders(
      queue: t.queue,
      files: t.adapter(over: over),
      now: () => t.now,
    ).prepare('b1');

    expect(outcome.isReady, isTrue);
    final paths = t.wire.seen.map((r) => r.path).toSet();
    expect(paths, containsAll(['/api/files/v1/spaces', '/api/v1/shares']));
    expect(paths, contains('/api/v1/share-links'));
    for (final r in t.wire.seen) {
      expect(
        r.headers['authorization'],
        'Bearer $sessionToken',
        reason: r.path,
      );
    }
    expect(origins, {t.session.server.origin.toString()});
    expect(t.authenticationFailures, 0);
  });

  test(
    'a run that is not current sends nothing and carries no token',
    () async {
      t.current = false;

      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(t.wire.dispatched, 0);
    },
  );

  test('the run is asked about before each request, not once', () async {
    await t.landing().prepare('b1');

    // Once before and once after every request, at least.
    expect(t.asked, greaterThanOrEqualTo(2 * t.wire.dispatched));
  });

  group('a run that stops holding between two requests of one call', () {
    for (final route in ['/api/v1/shares', '/api/v1/share-links']) {
      test(
        'after the answer to $route for the root, nothing else leaves',
        () async {
          final id = await t.recordedFolder();
          t.wire.onRequest = (r, _) {
            if (r.path == route && r.query['object'] == t.wire.root) {
              t.current = false;
            }
          };

          final outcome = await t.landing().prepare('b1');

          expect(outcome.isReady, isFalse);
          final last = t.wire.seen.last;
          expect((last.path, last.query['object']), (route, t.wire.root));
          expect(t.wire.seen.where((r) => r.query['object'] == id), isEmpty);
          expect((await t.queue.landingFolder('h1'))!.verifiedAt, isNull);
        },
      );
    }

    test('before the re-send of a conflicting create', () async {
      t.wire.addFolder('Shared to Stube');
      t.wire.onRequest = (r, nth) {
        if (r.method == 'POST' && nth == 0) t.current = false;
      };

      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(t.wire.seen.where((r) => r.method == 'POST'), hasLength(1));
    });

    test('before the re-send after a lost connection', () async {
      t.wire.answer = (r, nth) => null;
      var lost = 0;
      t.wire.onRequest = (r, nth) {
        if (r.method == 'POST' && lost++ == 0) {
          t.current = false;
          throw const FormatException('lost');
        }
      };

      final outcome = await t.landing().prepare('b1');

      expect(outcome.isReady, isFalse);
      expect(t.wire.seen.where((r) => r.method == 'POST'), hasLength(1));
      expect(t.wire.created, isEmpty);
    });
  });
}

/// A client that notes where each request goes before passing it on.
final class _Recording extends http.BaseClient {
  _Recording(this._inner, this._origins);

  final http.Client _inner;
  final Set<String> _origins;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) {
    _origins.add(request.url.origin);
    return _inner.send(request);
  }
}
