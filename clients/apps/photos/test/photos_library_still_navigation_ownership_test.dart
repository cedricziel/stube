import 'dart:async';
import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_still_preview.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

PhotosTimelineBucketItem _item(int n) => PhotosTimelineBucketItem.fromJson({
  'archived': false,
  'favourite': false,
  'has_motion': false,
  'id':
      'stube:photos:asset:018f0f3e-8b2a-7c11-9a4d-'
      '${n.toString().padLeft(12, '0')}',
  'kind': 'photo',
  'taken_local': '2026-04-05T23:30:00',
  'thumb_v': 'revision-$n',
});

StubeProblem _problem(String type, int status) =>
    StubeProblem(type: type, title: 'Synthetic $status', status: status);

const _forbidden = 'urn:stube:problem:forbidden';
const _unauthenticated = 'urn:stube:problem:unauthenticated';

class _Session extends Fake implements AccountSession {}

/// Answers each preview request on its own completer, keyed by asset id.
class _Client extends Fake implements OwnerAlbumContentsClient {
  final requests = <String>[];
  final _pending = <String, List<Completer<Stream<List<int>>>>>{};

  @override
  bool get endSessionOnAuthenticationFailure => false;

  @override
  Future<Stream<List<int>>> getAssetThumbnail({
    required String assetId,
    required String variant,
    String? version,
    bool Function()? canSendRequest,
    bool Function()? isFresh,
    ThumbnailTransfer? transfer,
  }) {
    requests.add(assetId);
    final held = Completer<Stream<List<int>>>();
    (_pending[assetId] ??= []).add(held);
    return held.future;
  }

  /// The latest request for [item]: an earlier one belongs to a viewer that may
  /// already be gone.
  Completer<Stream<List<int>>> _held(PhotosTimelineBucketItem item) =>
      _pending[item.id]!.removeLast();

  void body(PhotosTimelineBucketItem item) =>
      _held(item).complete(Stream.value(_png));

  void fail(PhotosTimelineBucketItem item, String type, int status) =>
      _held(item).completeError(_problem(type, status));
}

final _png = base64.decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA'
  '60e6kgAAAABJRU5ErkJggg==',
);

class _Observer extends NavigatorObserver {
  var pops = 0;
  final removed = <Route<dynamic>>[];
  void Function()? onPop;
  void Function()? onRemove;

  @override
  void didPop(Route<dynamic> route, Route<dynamic>? previousRoute) {
    pops++;
    onPop?.call();
  }

  @override
  void didRemove(Route<dynamic> route, Route<dynamic>? previousRoute) {
    removed.add(route);
    onRemove?.call();
  }
}

/// A viewer route whose closures are rebuilt per item, as the Library does.
class _Host {
  _Host(WidgetTester tester, this.first) : _tester = tester;

  final WidgetTester _tester;
  final PhotosTimelineBucketItem first;
  final client = _Client();
  final observer = _Observer();
  final current = ValueNotifier<PhotosTimelineBucketItem?>(null);
  final ownership = ValueNotifier<int>(0);
  final denied = <String>[];
  final reauthentications = <String>[];
  var retires = 0;
  var retiresAtPop = -1;
  var retiresAtRemove = -1;

  Future<void> open() async {
    await _tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        navigatorObservers: [observer],
        home: const Scaffold(body: Text('Library')),
      ),
    );
    await push();
  }

  /// Opens a viewer on [first], as the Library does, with closures per item.
  Future<void> push() async {
    current.value = first;
    observer.onPop = () => retiresAtPop = retires;
    observer.onRemove = () => retiresAtRemove = retires;
    final route = MaterialPageRoute<void>(
      builder: (_) => ValueListenableBuilder<PhotosTimelineBucketItem?>(
        valueListenable: current,
        builder: (_, item, _) => PhotosLibraryStillPreview(
          session: _Session(),
          item: item!,
          isSessionActive: (_) => true,
          isCurrent: () => current.value == item,
          ownershipChanges: ownership,
          createClient: ({required session, required isCurrent}) => client,
          onAssetDenied: () {
            denied.add(item.id);
            ownership.value++;
          },
          onReauthenticationRequired: () => reauthentications.add(item.id),
          onAutomaticRetire: () => retires++,
          retryDeadline: () => null,
          onRetryAfter: (_) {},
        ),
      ),
    );
    unawaited(
      _tester.state<NavigatorState>(find.byType(Navigator)).push<void>(route),
    );
    await _tester.pump();
    await _tester.pump(const Duration(milliseconds: 400));
  }

  Future<void> moveTo(PhotosTimelineBucketItem item) async {
    current.value = item;
    await _tester.pump();
  }

  /// Delivers the queued microtasks of a response, then builds the result.
  Future<void> deliver() async {
    await _tester.pump();
    await _tester.pump();
  }

  void dispose() {
    current.dispose();
    ownership.dispose();
  }
}

Finder get _viewer => find.text('Still preview');
Finder get _image => find.byType(Image);

void main() {
  late _Host host;
  final a = _item(1);
  final b = _item(2);
  final c = _item(3);
  final d = _item(4);

  Future<_Host> open(WidgetTester tester) async {
    host = _Host(tester, a);
    addTearDown(host.dispose);
    await host.open();
    return host;
  }

  testWidgets(
    'photos_library_still_automatic_retire_runs_before_pop_and_never_on_manual_back',
    (tester) async {
      await open(tester);
      await tester.tap(find.byTooltip('Back to Library'));
      await tester.pumpAndSettle();
      expect(host.observer.pops, 1);
      expect(host.retires, 0, reason: 'manual Back is not an automatic retire');

      host.retires = 0;
      host.observer.pops = 0;
      await host.push();
      host.ownership.value++;
      await tester.pump();
      expect(host.retires, 1, reason: 'retired synchronously, before the pop');
      await tester.pumpAndSettle();
      expect(host.observer.pops, 1);
      expect(host.retiresAtPop, 1);

      expect(host.client.requests, [a.id, a.id], reason: 'two viewers asked');
      host.client.fail(a, _forbidden, 403);
      await tester.pumpAndSettle();
      expect(host.retires, 1, reason: 'a closed viewer retires only once');

      host.retires = 0;
      await host.push();
      final navigator = tester.state<NavigatorState>(find.byType(Navigator));
      unawaited(
        navigator.push<void>(
          MaterialPageRoute<void>(builder: (_) => const Text('Cover')),
        ),
      );
      await tester.pumpAndSettle();
      host.ownership.value++;
      await tester.pump();
      expect(host.observer.removed, hasLength(1), reason: 'covered: removed');
      expect(host.retiresAtRemove, 1, reason: 'retired before the removal');
      expect(host.retires, 1);
    },
  );

  testWidgets(
    'photos_library_still_automatic_retire_runs_once_when_grid_revocation_races_own_denial',
    (tester) async {
      await open(tester);
      host.client.fail(a, _forbidden, 403);
      await host.deliver();
      expect(host.retires, 1);
      expect(host.retiresAtPop, 1, reason: 'before the own pop');
      host.ownership.value++;
      await tester.pumpAndSettle();
      expect(host.retires, 1);
      expect(host.denied, [a.id]);
      expect(host.observer.pops, 1);
    },
  );

  testWidgets(
    'photos_library_still_a_to_b_denial_quarantines_only_b_and_closes',
    (tester) async {
      await open(tester);
      await host.moveTo(b);
      expect(host.client.requests, [a.id, b.id]);
      host.client.fail(b, _forbidden, 403);
      await host.deliver();
      expect(host.denied, [b.id], reason: 'only the current asset is denied');
      expect(host.retires, 1);
      await tester.pumpAndSettle();
      expect(_viewer, findsNothing);
      expect(host.observer.pops, 1);
    },
  );

  testWidgets('photos_library_still_late_errors_after_navigation_are_inert', (
    tester,
  ) async {
    await open(tester);
    await host.moveTo(b);
    await host.moveTo(c);
    await host.moveTo(d);
    host.client.fail(a, _forbidden, 403);
    host.client.fail(b, _unauthenticated, 401);
    host.client.body(c);
    await host.deliver();
    expect(host.denied, isEmpty);
    expect(host.reauthentications, isEmpty);
    expect(host.retires, 0);
    expect(_image, findsNothing, reason: 'a late body for C never paints');
    host.client.body(d);
    await host.deliver();
    await tester.pump(const Duration(milliseconds: 100));
    expect(_image, findsOneWidget);
    expect(_viewer, findsOneWidget);
    expect(host.observer.pops, 0);
    expect(host.denied, isEmpty);
  });

  testWidgets(
    'photos_library_still_derivative_unavailable_retries_same_preview',
    (tester) async {
      await open(tester);
      await host.moveTo(b);
      host.client.fail(b, 'urn:stube:problem:derivative-unavailable', 404);
      await host.deliver();
      expect(find.text('Retry'), findsOneWidget);
      expect(host.denied, isEmpty);
      await tester.tap(find.text('Retry'));
      await tester.pump();
      expect(host.client.requests, [a.id, b.id, b.id]);
      host.client.body(b);
      await host.deliver();
      await tester.pump(const Duration(milliseconds: 100));
      expect(_image, findsOneWidget);
    },
  );

  testWidgets('photos_library_still_untyped_403_and_404_stay_retryable', (
    tester,
  ) async {
    await open(tester);
    await host.moveTo(b);
    host.client.fail(b, 'about:blank', 403);
    await host.deliver();
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    await tester.pump();
    host.client.fail(b, 'about:blank', 404);
    await host.deliver();
    expect(find.text('Retry'), findsOneWidget);
    expect(host.denied, isEmpty);
    expect(host.retires, 0);
    expect(host.observer.pops, 0);
    expect(host.client.requests, [a.id, b.id, b.id]);
  });
}
