// The Search action on the Library destination (photos-online-search group 7, task 7.1): one
// accessible action, offered only for a confirmed snapshot listing `photos/asset` after the
// Library read succeeded, absent on Albums, and nothing else added to the Library.

import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/app_root.dart';
import 'package:photos/main.dart';
import 'package:photos/photos_library_navigation.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

const _buckets = '/api/photos/v1/timeline/buckets';

/// The claims of a synthetic access token, as the server mints them.
final _claims = base64Url
    .encode(
      utf8.encode(
        jsonEncode({
          'sub': subject,
          'sid': 'session-1',
          'hh': 'stube:identity:household:h1',
        }),
      ),
    )
    .replaceAll('=', '');

final _identity = DiscoveryIdentity(
  origin: Uri.parse(home),
  accountKey: accountKeyFor(Uri.parse(home), subject),
);

Widget _navigation({ValueListenable<bool>? offered, VoidCallback? onSearch}) =>
    MaterialApp(
      theme: StubeTheme.light(),
      home: PhotosLibraryNavigation(
        library: const Center(child: Text('Library slot')),
        albums: const Center(child: Text('Albums slot')),
        accountName: 'Alex',
        onAccount: () {},
        searchOffered: offered,
        onSearch: onSearch == null
            ? null
            : ({required focusQuery}) => onSearch(),
      ),
    );

DiscoverySnapshot _snapshot({
  DiscoveryStatus status = DiscoveryStatus.succeeded,
  DiscoveryIdentity? identity,
  List<Object?>? sources = const ['photos/asset'],
  DiscoveryConfirmation? confirmation,
  Map<String, Map<String, Object?>>? lastKnown,
}) {
  final id = identity ?? _identity;
  final succeeded = status == DiscoveryStatus.succeeded;
  return DiscoverySnapshot(
    identity: id,
    generation: 1,
    status: status,
    confirmation:
        confirmation ?? (succeeded ? DiscoveryConfirmation(id, 1) : null),
    capabilities: succeeded
        ? {
            if (sources != null) 'search': {'source_types': sources},
          }
        : null,
    lastKnown: lastKnown,
  );
}

void main() {
  group('the action in the navigation', () {
    testWidgets(
      'photos_search_action_has_an_accessible_name_and_a_tap_target',
      (tester) async {
        final handle = tester.ensureSemantics();
        var opened = 0;
        await tester.pumpWidget(
          _navigation(offered: ValueNotifier(true), onSearch: () => opened++),
        );

        expect(find.byTooltip('Search'), findsOneWidget);
        final node = tester.getSemantics(find.byTooltip('Search'));
        expect(node.tooltip, 'Search');
        expect(node.flagsCollection.isButton, isTrue);
        expect(node.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
        await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
        await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
        expect(
          tester
              .getSize(
                find.byWidgetPredicate(
                  (w) => w is IconButton && w.tooltip == 'Search',
                ),
              )
              .shortestSide,
          greaterThanOrEqualTo(kMinInteractiveDimension),
        );
        await tester.tap(find.byTooltip('Search'));
        expect(opened, 1);
        handle.dispose();
      },
    );

    testWidgets('photos_find_requires_active_offer', (tester) async {
      final offered = ValueNotifier(false);
      var opened = 0;
      await tester.pumpWidget(
        _navigation(offered: offered, onSearch: () => opened++),
      );
      Future<void> pressFind() async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyEvent(LogicalKeyboardKey.keyF);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        await tester.pump();
      }

      await pressFind();
      expect(opened, 0);
      offered.value = true;
      await tester.pump();
      await pressFind();
      expect(opened, 1);
      await tester.tap(find.text('Albums'));
      await tester.pump();
      await pressFind();
      expect(opened, 1);
    });

    testWidgets('photos_search_action_is_absent_on_albums', (tester) async {
      await tester.pumpWidget(
        _navigation(offered: ValueNotifier(true), onSearch: () {}),
      );
      expect(find.byTooltip('Search'), findsOneWidget);

      await tester.tap(find.text('Albums'));
      await tester.pump();
      expect(find.text('Albums slot'), findsOneWidget);
      expect(find.byTooltip('Search'), findsNothing);
      expect(find.byTooltip('Account'), findsOneWidget);

      await tester.tap(find.text('Library'));
      await tester.pump();
      expect(find.byTooltip('Search'), findsOneWidget);
    });

    testWidgets(
      'photos_search_action_hidden_when_library_is_not_the_active_destination',
      (tester) async {
        final offered = ValueNotifier(true);
        await tester.pumpWidget(_navigation(offered: offered, onSearch: () {}));
        await tester.tap(find.text('Albums'));
        await tester.pump();

        offered.value = false;
        await tester.pump();
        offered.value = true;
        await tester.pump();
        expect(
          find.byTooltip('Search'),
          findsNothing,
          reason: 'an offer arriving while Albums is shown stays out of Albums',
        );
      },
    );

    testWidgets('photos_library_has_only_the_search_action_added', (
      tester,
    ) async {
      final offered = ValueNotifier(false);
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      await tester.pumpWidget(_navigation(offered: offered, onSearch: () {}));
      final before = tester.widget<AppBar>(find.byType(AppBar)).actions!.length;
      expect(before, 1);
      expect(find.byTooltip('Account'), findsOneWidget);

      offered.value = true;
      await tester.pump();

      final actions = tester.widget<AppBar>(find.byType(AppBar)).actions!;
      expect(actions, hasLength(2), reason: 'Search and Account, nothing else');
      expect(find.byType(IconButton), findsNWidgets(2));
      expect(find.byTooltip('Search'), findsOneWidget);
      expect(find.byTooltip('Account'), findsOneWidget);
      expect(find.text('Retry'), findsNothing);
      expect(find.text('More'), findsNothing);
      expect(find.byType(NavigationDestination), findsNWidgets(2));
    });

    testWidgets('photos_search_action_is_never_offered_without_a_listener', (
      tester,
    ) async {
      await tester.pumpWidget(_navigation());
      expect(find.byTooltip('Search'), findsNothing);
      expect(tester.widget<AppBar>(find.byType(AppBar)).actions, hasLength(1));
    });
  });

  group('what makes the offer', () {
    test('an_idle_snapshot_offers_nothing', () {
      expect(photosSearchSupported(DiscoverySnapshot(), _identity), isFalse);
      expect(
        photosSearchSupported(
          _snapshot(status: DiscoveryStatus.idle, sources: null),
          _identity,
        ),
        isFalse,
      );
    });

    test('photos_search_action_hidden_while_availability_is_pending', () {
      final pending = _snapshot(
        status: DiscoveryStatus.pending,
        lastKnown: {
          'search': {
            'source_types': ['photos/asset'],
          },
        },
      );
      expect(pending.capability('search').offered, isTrue);
      expect(photosSearchSupported(pending, _identity), isFalse);
    });

    test(
      'photos_search_failed_refresh_offers_no_search_even_for_the_same_account',
      () {
        final failed = DiscoverySnapshot(
          identity: _identity,
          generation: 2,
          status: DiscoveryStatus.failed,
          failure: DiscoveryFailureReason.unreachable,
          lastKnown: {
            'search': {
              'source_types': ['photos/asset'],
            },
          },
        );
        expect(failed.capability('search').lastKnown, CapabilityKind.supported);
        expect(photosSearchSupported(failed, _identity), isFalse);
      },
    );

    test('photos_search_action_hidden_when_server_lacks_the_photos_source', () {
      expect(
        photosSearchSupported(_snapshot(sources: const []), _identity),
        isFalse,
      );
      expect(
        photosSearchSupported(
          _snapshot(sources: const ['files/file']),
          _identity,
        ),
        isFalse,
      );
      expect(
        photosSearchSupported(_snapshot(sources: null), _identity),
        isFalse,
      );
      expect(
        photosSearchSupported(
          _snapshot(sources: const ['photos/asset']),
          _identity,
        ),
        isTrue,
      );
    });

    test('a_snapshot_of_another_identity_offers_nothing', () {
      final other = DiscoveryIdentity(
        origin: Uri.parse(home),
        accountKey: 'someone-else',
      );
      expect(
        photosSearchSupported(_snapshot(identity: other), _identity),
        isFalse,
      );
    });

    test(
      'photos_search_offer_follows_the_library_read_and_the_snapshot',
      () async {
        var snapshot = _snapshot(status: DiscoveryStatus.pending);
        final changes = StreamController<DiscoverySnapshot>.broadcast(
          sync: true,
        );
        final read = ValueNotifier(false);
        final offer = PhotosSearchOffer(
          identity: _identity,
          snapshot: () => snapshot,
          snapshots: changes.stream,
          libraryRead: read,
        );
        addTearDown(offer.dispose);
        addTearDown(changes.close);
        var notified = 0;
        offer.addListener(() => notified++);
        expect(offer.value, isFalse);

        read.value = true;
        expect(offer.value, isFalse, reason: 'the snapshot is still pending');

        snapshot = _snapshot();
        changes.add(snapshot);
        expect(offer.value, isTrue);
        expect(notified, 1);

        changes.add(snapshot);
        expect(notified, 1, reason: 'an unchanged offer is not announced');

        snapshot = _snapshot(sources: const []);
        changes.add(snapshot);
        expect(offer.value, isFalse);

        snapshot = _snapshot();
        changes.add(snapshot);
        read.value = false;
        expect(
          offer.value,
          isFalse,
          reason: 'the Library read no longer holds',
        );
      },
    );
  });

  group('in the signed-in app', () {
    late Phone phone;
    late DateTime clock;
    late List<http.Request> asked;
    late Map<String, Object?>? search;
    late int bucketStatus;
    Completer<void>? discoveryGate;
    Completer<void>? bucketGate;
    final nextDiscovery = <Future<http.Response> Function()>[];

    http.Response json(Object body, [int status = 200]) => http.Response(
      jsonEncode(body),
      status,
      headers: {'content-type': 'application/json'},
    );

    Map<String, Object?> doc() => {
      'name': 'Home',
      'version': '0.1.0',
      'modules': const <Object?>[],
      'links': {
        'openid-configuration': '$home/.well-known/openid-configuration',
      },
      'search': ?search,
    };

    setUp(() async {
      phone = await Phone.create();
      clock = DateTime.now().toUtc();
      asked = [];
      search = {
        'source_types': <Object?>['photos/asset'],
      };
      bucketStatus = 200;
      discoveryGate = null;
      bucketGate = null;
      nextDiscovery.clear();
    });
    tearDown(() => phone.dispose());

    Future<void> open(
      WidgetTester tester, {
      bool libraryRead = true,
      bool awaitSignals = true,
    }) async {
      await real(tester, phone.seed);
      await tester.pumpWidget(
        StubeApp(
          httpClient: MockClient((request) async {
            asked.add(request);
            switch (request.url.path) {
              case '/oauth/token':
                return json({
                  'access_token': 'e30.$_claims.sig',
                  'refresh_token': refreshToken,
                  'token_type': 'Bearer',
                  'expires_in': 3600,
                  'scope': 'openid offline_access core:read photos:read',
                });
              case '/.well-known/stube':
                await discoveryGate?.future;
                if (nextDiscovery.isNotEmpty) {
                  return nextDiscovery.removeAt(0)();
                }
                return json(doc());
              case _buckets:
                await bucketGate?.future;
                return bucketStatus == 200
                    ? json({'buckets': const <Object?>[]})
                    : http.Response(
                        jsonEncode({
                          'type': 'urn:stube:problem:forbidden',
                          'title': 'Synthetic forbidden',
                          'status': bucketStatus,
                        }),
                        bucketStatus,
                        headers: {'content-type': 'application/problem+json'},
                      );
            }
            return http.Response('', 404);
          }),
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          now: () => clock,
        ),
      );
      await settle(
        tester,
        done: () =>
            find.byTooltip('Account').evaluate().isNotEmpty &&
            (!libraryRead ||
                find.text('Loading your library').evaluate().isEmpty),
      );
      await elapse(tester);
      // `settle` gives up quietly after about two seconds of real time; a slow runner would then
      // assert before discovery and the Library read finished. Wait for the two signals the
      // offer is made of, and say which one never came.
      if (awaitSignals &&
          libraryRead &&
          discoveryGate == null &&
          bucketGate == null) {
        bool discovered() {
          final status = tester
              .state<AppRootState>(find.byType(AppRoot))
              .discoveryView
              ?.snapshot
              .status;
          return status == DiscoveryStatus.succeeded ||
              status == DiscoveryStatus.failed;
        }

        bool bucketsRead() => asked.any((r) => r.url.path == _buckets);
        for (var i = 0; i < 600 && !(discovered() && bucketsRead()); i++) {
          await tester.runAsync(
            () => Future<void>.delayed(const Duration(milliseconds: 25)),
          );
          await tester.pump(const Duration(milliseconds: 50));
        }
        expect(discovered(), isTrue, reason: 'discovery never finished');
        expect(bucketsRead(), isTrue, reason: 'the Library never read');
        await settle(
          tester,
          done: () => find.text('Loading your library').evaluate().isEmpty,
        );
        await elapse(tester);
      }
    }

    Future<void> foreground(WidgetTester tester) async {
      clock = clock.add(const Duration(seconds: 5));
      for (final state in [
        AppLifecycleState.inactive,
        AppLifecycleState.hidden,
        AppLifecycleState.paused,
        AppLifecycleState.hidden,
        AppLifecycleState.inactive,
        AppLifecycleState.resumed,
      ]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
      await tester.pump();
      await elapse(tester);
    }

    Future<void> searchOffered(WidgetTester tester) => settleOrFail(
      tester,
      done: () => find.byTooltip('Search').evaluate().isNotEmpty,
      what: 'the Search action',
    );

    int discoveryAsks() =>
        asked.where((r) => r.url.path == '/.well-known/stube').length;

    bool searchSent() => asked.any(
      (r) =>
          r.url.path.contains('search') && r.url.path != '/.well-known/stube',
    );

    testWidgets('photos_search_action_hidden_until_library_read_succeeded', (
      tester,
    ) async {
      bucketGate = Completer<void>();
      await open(tester, libraryRead: false);
      expect(
        tester
            .state<AppRootState>(find.byType(AppRoot))
            .discoveryView!
            .snapshot
            .status,
        DiscoveryStatus.succeeded,
      );
      expect(find.byTooltip('Search'), findsNothing, reason: 'read pending');

      bucketGate!.complete();
      await searchOffered(tester);
      expect(find.byTooltip('Search'), findsOneWidget);
      expect(searchSent(), isFalse, reason: 'offering sends nothing');
    });

    testWidgets('photos_search_action_hidden_when_library_denied', (
      tester,
    ) async {
      bucketStatus = 403;
      await open(tester);

      expect(find.text('No access to Photos'), findsOneWidget);
      expect(find.byTooltip('Search'), findsNothing);
    });

    testWidgets(
      'photos_search_action_hidden_when_server_lacks_the_photos_source',
      (tester) async {
        search = {'source_types': <Object?>[]};
        await open(tester);

        expect(find.byTooltip('Search'), findsNothing);
        search = null;
        await foreground(tester);
        expect(find.byTooltip('Search'), findsNothing);
      },
    );

    testWidgets(
      'photos_search_action_hidden_while_availability_is_pending_and_library_stays_usable',
      (tester) async {
        discoveryGate = Completer<void>();
        await open(tester);

        final view = tester
            .state<AppRootState>(find.byType(AppRoot))
            .discoveryView!;
        expect(view.snapshot.status, DiscoveryStatus.pending);
        expect(find.byTooltip('Search'), findsNothing);
        expect(find.byTooltip('Account'), findsOneWidget);
        expect(
          find.text('No photos yet'),
          findsOneWidget,
          reason: 'Library works',
        );

        discoveryGate!.complete();
        await searchOffered(tester);
        expect(find.byTooltip('Search'), findsOneWidget);
      },
    );

    testWidgets(
      'photos_search_action_appears_after_refresh_adds_the_source_without_sign_in',
      (tester) async {
        search = {'source_types': <Object?>[]};
        await open(tester);
        expect(find.byTooltip('Search'), findsNothing);
        final asks = asked.length;

        search = {
          'source_types': <Object?>['photos/asset'],
        };
        await foreground(tester);
        await searchOffered(tester);

        expect(find.byTooltip('Search'), findsOneWidget);
        expect(
          asked.skip(asks).where((r) => r.url.path.contains('oauth')),
          isEmpty,
          reason: 'no sign-in',
        );
      },
    );

    testWidgets(
      'photos_search_action_disappears_after_refresh_removes_the_source',
      (tester) async {
        await open(tester);
        expect(find.byTooltip('Search'), findsOneWidget);

        search = {'source_types': <Object?>[]};
        await foreground(tester);
        await settleOrFail(
          tester,
          done: () => find.byTooltip('Search').evaluate().isEmpty,
          what: 'the Search action to go',
        );

        expect(find.byTooltip('Search'), findsNothing);
        expect(find.byTooltip('Account'), findsOneWidget);
      },
    );

    testWidgets(
      'photos_search_failed_refresh_offers_no_search_even_for_the_same_account',
      (tester) async {
        await open(tester);
        expect(find.byTooltip('Search'), findsOneWidget);

        nextDiscovery.add(() async => http.Response('', 500));
        await foreground(tester);

        final view = tester
            .state<AppRootState>(find.byType(AppRoot))
            .discoveryView!;
        expect(view.snapshot.status, DiscoveryStatus.failed);
        expect(
          view.snapshot.capability('search').lastKnown,
          CapabilityKind.supported,
        );
        expect(find.byTooltip('Search'), findsNothing);
      },
    );

    testWidgets(
      'photos_library_failed_availability_shows_no_search_and_no_new_action',
      (tester) async {
        nextDiscovery.add(() async => http.Response('', 500));
        await open(tester);

        final view = tester
            .state<AppRootState>(find.byType(AppRoot))
            .discoveryView!;
        expect(view.snapshot.status, DiscoveryStatus.failed);
        expect(find.byTooltip('Search'), findsNothing);
        expect(find.text('Retry'), findsNothing);
        expect(
          tester.widget<AppBar>(find.byType(AppBar)).actions,
          hasLength(1),
          reason: 'only the account avatar',
        );
        expect(
          find.text('No photos yet'),
          findsOneWidget,
          reason: 'Library is intact',
        );
      },
    );

    Future<void> slowDiscovery(WidgetTester tester, Duration after) async {
      final slow = Completer<http.Response>();
      nextDiscovery.add(() => slow.future);
      // A real timer: the server answers after the wall clock, not after a pumped frame.
      await tester.runAsync(() async {
        Timer(after, () => slow.complete(json(doc())));
      });
    }

    testWidgets(
      'photos_search_action_is_offered_once_a_slow_discovery_and_library_read_finish',
      (tester) async {
        await slowDiscovery(tester, const Duration(seconds: 5));
        await open(tester);
        expect(find.byTooltip('Search'), findsOneWidget);
      },
    );

    testWidgets('photos_search_action_is_unchanged_by_a_held_foreground', (
      tester,
    ) async {
      await open(tester);
      expect(find.byTooltip('Search'), findsOneWidget);
      final view = tester
          .state<AppRootState>(find.byType(AppRoot))
          .discoveryView!;

      // A foreground that a later one supersedes learns of a Retry-After once it is too late to
      // matter to the round, but the origin is held from then on.
      final late = Completer<http.Response>();
      nextDiscovery.add(() => late.future);
      await foreground(tester);
      expect(view.snapshot.status, DiscoveryStatus.pending);
      await foreground(tester);
      late.complete(http.Response('', 429, headers: {'retry-after': '600'}));
      await elapse(tester);
      expect(view.snapshot.status, DiscoveryStatus.succeeded);
      final asks = discoveryAsks();
      expect(find.byTooltip('Search'), findsOneWidget);
      final before = view.snapshot;

      await foreground(tester);

      expect(discoveryAsks(), asks, reason: 'a held foreground sends nothing');
      expect(identical(view.snapshot, before), isTrue, reason: 'snapshot kept');
      expect(find.byTooltip('Search'), findsOneWidget, reason: 'offer kept');
    });

    testWidgets('photos_search_action_has_accessible_name_and_opens_screen', (
      tester,
    ) async {
      await open(tester);

      await tester.tap(find.byTooltip('Search'));
      await tester.pumpAndSettle();

      expect(find.widgetWithText(AppBar, 'Search'), findsOneWidget);
      expect(find.byType(TextField), findsOneWidget);
      expect(searchSent(), isFalse, reason: 'opening sends nothing');
    });

    testWidgets('photos_search_back_returns_to_library', (tester) async {
      await open(tester);
      await tester.tap(find.byTooltip('Search'));
      await tester.pumpAndSettle();

      await tester.tap(find.byType(BackButton));
      await tester.pumpAndSettle();

      expect(find.byType(TextField), findsNothing);
      expect(find.byTooltip('Search'), findsOneWidget);
      expect(find.text('No photos yet'), findsOneWidget);
    });

    testWidgets('photos_search_screen_has_no_inactive_controls', (
      tester,
    ) async {
      await open(tester);
      await tester.tap(find.byTooltip('Search'));
      await tester.pumpAndSettle();

      expect(find.byType(TextField), findsOneWidget);
      for (final control in [
        find.byType(FilterChip),
        find.byType(ChoiceChip),
        find.byType(DropdownButton<String>),
        find.byType(Switch),
        find.byType(Checkbox),
        find.byType(PopupMenuButton<Object?>),
        find.text('Retry'),
      ]) {
        expect(control, findsNothing);
      }
      final buttons = tester.widgetList<ButtonStyleButton>(
        find.bySubtype<ButtonStyleButton>(),
      );
      for (final button in buttons) {
        expect(button.enabled, isTrue, reason: 'no disabled button');
      }
    });

    testWidgets('photos_search_offers_and_sends_nothing_while_unbound', (
      tester,
    ) async {
      await real(tester, () => phone.seed(signIn: false));
      await tester.pumpWidget(
        StubeApp(
          httpClient: MockClient((request) async {
            asked.add(request);
            return http.Response('', 404);
          }),
          openStorage: phone.open,
          secrets: phone.secrets,
          lockTimeout: const Duration(milliseconds: 200),
          now: () => clock,
        ),
      );
      await settle(tester);
      await elapse(tester);

      expect(find.byTooltip('Search'), findsNothing);
      expect(searchSent(), isFalse);
      expect(
        tester
            .state<AppRootState>(find.byType(AppRoot))
            .discoveryView
            ?.snapshot
            .status,
        anyOf(isNull, DiscoveryStatus.idle),
      );
    });
  });
}
