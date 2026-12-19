import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_module/stube_module.dart'
    show UploadClaim, UploadsHandoff;
import 'package:webview_flutter/webview_flutter.dart';

import 'support/host_webview_platform.dart';
import 'support/manifest_fixtures.dart';

/// Completed uploads reach a module through `uploads.take`, once (mobile-apps A17).
void main() {
  final origin = Uri.parse('https://home.example.test');
  const doneUrl = 'https://home.example.test/bff/handoff/done';
  final now = DateTime.utc(2026, 12, 19, 10);
  final claim = UploadClaim(
    name: 'report.pdf',
    type: 'application/pdf',
    blake3: 'a' * 64,
    size: 1234,
    claimExpiresAt: DateTime.utc(2026, 12, 19, 10, 30),
  );

  late HostWebViewPlatform platform;
  late HostController page;
  late WebViewController controller;
  late ModuleWebViewHandoff handoff;
  late HostPageAssets assets;
  late String bundleContract;
  late int manifestReads;
  late bool manifestFails;
  late DateTime clock;

  UploadsHandoff share({
    String moduleId = 'files',
    String account = fixtureAccountId,
    String household = fixtureHouseholdId,
    String path = '/save',
    List<UploadClaim>? claims,
  }) => UploadsHandoff(
    accountId: account,
    householdId: household,
    moduleId: moduleId,
    path: path,
    claims: claims ?? [claim],
  );

  ModuleWebViewHost make(UploadsHandoff? uploads, {String route = '/save'}) =>
      ModuleWebViewHost(
        moduleId: 'files',
        expectedAccountId: fixtureAccountId,
        expectedHouseholdId: fixtureHouseholdId,
        openExternal: (_) async {},
        origin: origin,
        controller: controller,
        handoff: handoff,
        readManifest: () async {
          manifestReads++;
          if (manifestFails) {
            manifestFails = false;
            throw const UiManifestException(UiManifestFailure.unavailable);
          }
          return {
            ...manifestJson([
              manifestModule('files', bundleContract: bundleContract),
            ]),
            'import_map': {'imports': <String, String>{}},
          };
        },
        assets: assets,
        onNavigate: (_, {required replace}) {},
        route: route,
        uploads: uploads,
        now: () => clock,
      );

  void post(int id, String method, [Map<String, Object?> args = const {}]) =>
      page.post(
        bridgeChannelName,
        jsonEncode({'id': id, 'method': method, 'args': args}),
      );

  Future<void> settle() => Future<void>.delayed(Duration.zero);

  Future<void> open(ModuleWebViewHost host) async {
    await host.open();
    await settle();
  }

  Future<void> verify([int id = 1]) async {
    post(id, 'session.verify', {
      'accountId': fixtureAccountId,
      'householdId': fixtureHouseholdId,
    });
    await settle();
  }

  /// The decoded answer to the call with [id].
  Map<String, Object?> answer(int id) {
    final script = page.scripts.lastWhere(
      (s) => s.startsWith('window.__stubeBridgeReply($id,'),
    );
    final body = script.substring('window.__stubeBridgeReply($id, '.length);
    return jsonDecode(body.substring(0, body.length - 1))
        as Map<String, Object?>;
  }

  Future<Map<String, Object?>> take(int id) async {
    post(id, 'uploads.take');
    await settle();
    return answer(id);
  }

  String errorCode(Map<String, Object?> reply) =>
      (reply['error']! as Map<String, Object?>)['code']! as String;

  setUp(() {
    platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    controller = WebViewController();
    page = platform.controllers.single as HostController;
    page.onLoad = (request) async {
      await page.delegate.navigate(doneUrl);
      page.delegate.onPageFinished!(doneUrl);
    };
    assets = HostPageAssets(
      template: File('assets/host/host.html').readAsStringSync(),
      bridge: File('assets/host/host.js').readAsStringSync(),
    );
    handoff = ModuleWebViewHandoff(
      origin: origin,
      codes: _Codes(),
      controller: controller,
      cookies: _Cookies(),
    );
    bundleContract = '^1.3';
    manifestReads = 0;
    manifestFails = false;
    clock = now;
  });

  tearDown(() => handoff.dispose());

  group('allowed', () {
    test('the_page_is_told_a_share_is_pending_and_takes_the_claims', () async {
      final host = make(share());
      await open(host);

      final html = page.pages.single.html;
      expect(html, contains('"intent":{"kind":"share","uploads":"pending"}'));
      expect(html, isNot(contains('a' * 64)));
      expect(html, isNot(contains('report.pdf')));
      expect(host.uploadsPending, isTrue);

      await verify();
      final reply = await take(2);

      expect(reply['result'], {
        'uploads': [claim.toJson()],
      });
      expect(host.uploadsPending, isFalse);
      expect(host.uploadsDelivered, isTrue);
    });

    test('a_share_with_no_claims_leaves_the_page_without_a_marker', () async {
      final host = make(null);
      await open(host);

      expect(page.pages.single.html, isNot(contains('"intent"')));
      expect(host.uploadsPending, isFalse);
      await verify();
      expect(errorCode(await take(2)), 'denied');
    });
  });

  group('denied', () {
    for (final entry in {
      'another_module': share(moduleId: 'photos'),
      'another_household': share(
        household: 'stube:core:household:0190c1c2-0000-7000-8000-0000000000ff',
      ),
      'another_account': share(
        account: 'stube:core:account:0190c1c2-0000-7000-8000-0000000000ff',
      ),
      'another_route': share(path: '/folder/x'),
      'no_claims': share(claims: const []),
    }.entries) {
      test(
        'claims_for_${entry.key}_are_not_offered_and_nothing_loads',
        () async {
          final host = make(entry.value);
          await open(host);

          expect(host.state, ModuleWebViewState.failed);
          expect(host.failureCode, 'uploads-denied');
          expect(page.pages, isEmpty);
          expect(host.uploadsPending, isFalse);
          expect(host.uploadsDelivered, isFalse);
        },
      );
    }

    for (final range in ['^1', '^1.2', '^1.2.9']) {
      test('a_bundle_declaring_${range}_is_not_offered_claims', () async {
        bundleContract = range;
        final host = make(share());
        await open(host);

        expect(host.failureCode, 'uploads-denied');
        expect(page.pages, isEmpty);
        expect(host.uploadsPending, isFalse);
      });
    }

    test('asking_before_the_session_is_verified_gets_nothing', () async {
      final host = make(share());
      await open(host);

      expect(errorCode(await take(1)), 'out-of-order');
      expect(host.uploadsPending, isTrue);
      expect(page.scripts.join(), isNot(contains('a' * 64)));

      await verify(2);
      expect((await take(3))['result'], isNotNull);
    });

    test('a_session_of_another_account_is_never_given_the_claims', () async {
      final host = make(share());
      await open(host);

      post(1, 'session.verify', {
        'accountId': 'stube:core:account:0190c1c2-0000-7000-8000-0000000000ff',
        'householdId': fixtureHouseholdId,
      });
      await settle();
      final reply = answer(1);
      await take(2);

      expect(errorCode(await take(3)), 'out-of-order');
      expect(errorCode(reply), 'session-mismatch');
      expect(host.uploadsDelivered, isFalse);
      expect(page.scripts.join(), isNot(contains('a' * 64)));
    });

    test('a_retry_before_the_take_offers_the_claims_again', () async {
      manifestFails = true;
      final host = make(share());
      await open(host);
      expect(host.failureCode, 'manifest');
      expect(host.uploadsPending, isTrue);

      await host.retry();
      await settle();
      await verify();

      expect(page.pages.last.html, contains('"uploads":"pending"'));
      expect((await take(2))['result'], isNotNull);
    });

    test('a_retry_after_the_take_never_replays_the_claims', () async {
      final host = make(share());
      await open(host);
      await verify();
      await take(2);
      post(3, 'failed', {'code': 'mount-failed', 'message': 'x'});
      await settle();
      expect(host.state, ModuleWebViewState.failed);

      await host.retry();
      await settle();

      expect(manifestReads, 2);
      expect(page.pages.last.html, isNot(contains('"intent"')));
      await verify(4);
      expect(errorCode(await take(5)), 'denied');
      expect(host.uploadsDelivered, isTrue);
    });

    test('a_route_change_forgets_the_claims_for_good', () async {
      final host = make(share());
      await open(host);
      await host.routeChanged('/folder/x');
      await host.routeChanged('/save');
      await verify();

      expect(host.uploadsPending, isFalse);
      expect(errorCode(await take(2)), 'denied');
    });

    test('the_module_navigating_away_forgets_the_claims', () async {
      final host = make(share());
      await open(host);
      post(1, 'navigate', {'path': '/folder/x'});
      await settle();
      await verify(2);

      expect(host.uploadsPending, isFalse);
      expect(errorCode(await take(3)), 'denied');
    });

    test('the_same_route_with_a_query_keeps_them', () async {
      final host = make(share());
      await open(host);
      await host.routeChanged('/save?from=share');

      expect(host.uploadsPending, isTrue);
    });

    test('a_host_that_closed_forgets_the_claims', () async {
      final host = make(share());
      await open(host);
      await verify();
      host.dispose();

      expect(host.uploadsPending, isFalse);
    });
  });

  group('stale', () {
    test('a_claim_that_lapsed_answers_stale_and_is_gone', () async {
      final host = make(share());
      await open(host);
      await verify();
      clock = DateTime.utc(2026, 12, 19, 10, 30, 1);

      expect(errorCode(await take(2)), 'stale');
      expect(host.uploadsPending, isFalse);
      expect(host.uploadsDelivered, isTrue);
      expect(errorCode(await take(3)), 'out-of-order');
      expect(page.scripts.join(), isNot(contains('a' * 64)));
    });

    test('a_claim_about_to_lapse_is_stale_too', () async {
      final host = make(share());
      await open(host);
      await verify();
      clock = DateTime.utc(2026, 12, 19, 10, 29, 31);

      expect(errorCode(await take(2)), 'stale');
    });

    test('one_lapsed_claim_makes_the_whole_share_stale', () async {
      final soon = UploadClaim(
        name: 'b.pdf',
        type: 'application/pdf',
        blake3: 'b' * 64,
        size: 1,
        claimExpiresAt: DateTime.utc(2026, 12, 19, 10, 0, 10),
      );
      final host = make(share(claims: [claim, soon]));
      await open(host);
      await verify();

      expect(errorCode(await take(2)), 'stale');
      expect(page.scripts.join(), isNot(contains('a' * 64)));
    });

    test('a_claim_just_beyond_the_margin_is_given', () async {
      final host = make(share());
      await open(host);
      await verify();
      clock = DateTime.utc(2026, 12, 19, 10, 29, 29);

      expect((await take(2))['result'], isNotNull);
    });
  });

  group('secrecy', () {
    test('claims_print_as_counts_and_never_name_the_file', () {
      expect('$claim', 'UploadClaim(size: 1234)');
      expect('${share()}', 'UploadsHandoff(files, 1)');
      expect('${share()}${share()}', isNot(contains('report')));
    });

    test('a_claim_has_five_fields_and_no_upload_id_or_path', () {
      expect(claim.toJson().keys.toSet(), {
        'name',
        'type',
        'blake3',
        'size',
        'claimExpiresAt',
      });
      expect(claim.toJson()['claimExpiresAt'], '2026-12-19T10:30:00.000Z');
      expect(
        UploadClaim(
          name: 'a',
          type: 'b/c',
          blake3: 'a' * 64,
          size: 1,
          claimExpiresAt: DateTime(2026, 12, 19, 12),
        ).toJson()['claimExpiresAt'],
        endsWith('Z'),
      );
    });

    test('the_claims_reach_the_page_only_in_the_take_answer', () async {
      final host = make(share());
      await open(host);
      await verify();
      await take(2);

      final carriers = page.scripts.where((s) => s.contains('a' * 64));
      expect(carriers, hasLength(1));
      expect(carriers.single, startsWith('window.__stubeBridgeReply(2,'));
      expect(page.pages.where((p) => p.html.contains('a' * 64)), isEmpty);
      expect(host.failureCode, isNull);
    });
  });
}

class _Codes implements HandoffCodeSource {
  var _n = 0;

  @override
  Future<HandoffCode> issue() async => HandoffCode('code-${++_n}');
}

class _Cookies implements WebviewCookieStore {
  @override
  Future<void> clear() async {}
}
