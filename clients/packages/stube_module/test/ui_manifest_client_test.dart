import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:stube_module/src/module_mount_plan.dart';

import 'support/manifest_fixtures.dart';

void main() {
  final origin = Uri.parse('https://home.example.test');
  late List<http.Request> requests;
  late List<http.Response> answers;
  late List<bool> tokenAsks;
  var current = true;

  UiManifestClient client({
    Future<String?> Function({required bool refresh})? token,
  }) => UiManifestClient(
    origin: origin,
    token:
        token ??
        ({required refresh}) async {
          tokenAsks.add(refresh);
          return refresh ? 'fresh-token' : 'old-token';
        },
    httpClient: MockClient((request) async {
      requests.add(request);
      return answers.removeAt(0);
    }),
    isCurrent: () => current,
  );

  http.Response ok(Object body) => http.Response(jsonEncode(body), 200);

  Future<UiManifestFailure> failureOf(UiManifestClient c) async {
    try {
      await c.read();
    } on UiManifestException catch (e) {
      return e.failure;
    }
    fail('read() returned a manifest');
  }

  setUp(() {
    requests = [];
    answers = [];
    tokenAsks = [];
    current = true;
  });

  test('manifest_is_read_with_the_bearer_from_the_server_origin', () async {
    answers = [
      ok(manifestJson([manifestModule('files')])),
    ];

    final body = await client().read();

    expect(body['contract'], '1.1.0');
    expect(
      requests.single.url.toString(),
      'https://home.example.test/api/v1/ui/manifest',
    );
    expect(requests.single.headers['authorization'], 'Bearer old-token');
    expect(requests.single.headers.containsKey('cookie'), isFalse);
  });

  test('refused_token_is_refreshed_once', () async {
    answers = [http.Response('', 401), ok(manifestJson([]))];

    await client().read();

    expect(tokenAsks, [false, true]);
    expect(requests.last.headers['authorization'], 'Bearer fresh-token');
  });

  test('token_still_refused_after_a_refresh_means_sign_in_again', () async {
    answers = [http.Response('', 401), http.Response('', 401)];

    expect(await failureOf(client()), UiManifestFailure.signInAgain);
    expect(requests, hasLength(2));
  });

  test(
    'forbidden_server_and_unreadable_answers_are_distinct_failures',
    () async {
      answers = [http.Response('', 403)];
      expect(await failureOf(client()), UiManifestFailure.forbidden);
      answers = [http.Response('', 503)];
      expect(await failureOf(client()), UiManifestFailure.unavailable);
      answers = [http.Response('<html>', 200)];
      expect(await failureOf(client()), UiManifestFailure.unavailable);
      answers = [http.Response('[]', 200)];
      expect(await failureOf(client()), UiManifestFailure.unavailable);
    },
  );

  test('no_usable_token_asks_nothing_of_the_server', () async {
    expect(
      await failureOf(client(token: ({required refresh}) async => null)),
      UiManifestFailure.unavailable,
    );
    expect(requests, isEmpty);
  });

  test('reply_for_a_session_that_has_since_changed_is_dropped', () async {
    answers = [ok(manifestJson([]))];
    final c = client(
      token: ({required refresh}) async {
        current = false;
        return 'old-token';
      },
    );

    expect(await failureOf(c), UiManifestFailure.superseded);
    expect(requests, isEmpty);
  });

  group('mount plan', () {
    Map<String, Object?> withMap(Map<String, Object?> imports) => {
      ...manifestJson([manifestModule('files', bundleContract: '^1.1')]),
      'import_map': {'imports': imports},
    };

    test('reads_the_bundle_paths_and_the_import_map', () {
      final plan = ModuleMountPlan.fromManifest(
        withMap({'svelte': '/assets/rt/svelte-1.js'}),
        'files',
      );

      expect(plan.importMap, {'svelte': '/assets/rt/svelte-1.js'});
      expect(plan.bundleEntry, '/ui/modules/files/index.js');
      expect(plan.bundleContract, '^1.1');
      expect(plan.householdId, fixtureHouseholdId);
      expect(plan.config('files').toJson()['route'], '/');
    });

    test('a_manifest_without_its_household_is_unusable', () {
      final json = withMap({})..remove('household');
      expect(
        () => ModuleMountPlan.fromManifest(json, 'files'),
        throwsFormatException,
      );
    });

    test('a_manifest_without_an_import_map_has_an_empty_one', () {
      final plan = ModuleMountPlan.fromManifest(
        manifestJson([manifestModule('files')]),
        'files',
      );
      expect(plan.importMap, isEmpty);
    });

    test('paths_off_the_server_are_refused', () {
      for (final target in [
        'https://elsewhere.example/x.js',
        '//elsewhere.example/x.js',
        r'/a\b',
      ]) {
        expect(
          () => ModuleMountPlan.fromManifest(
            withMap({'svelte': target}),
            'files',
          ),
          throwsFormatException,
          reason: target,
        );
      }
    });

    test('modules_that_cannot_be_mounted_say_why', () {
      Object? refusal(Map<String, Object?> json) {
        try {
          ModuleMountPlan.fromManifest(json, 'files');
        } on ModuleMountRefused catch (e) {
          return e.refusal;
        }
        return null;
      }

      expect(
        refusal(manifestJson([manifestModule('music')])),
        ModuleMountRefusal.notEnabled,
      );
      expect(
        refusal(manifestJson([manifestModule('files', authorized: false)])),
        ModuleMountRefusal.forbidden,
      );
      expect(
        refusal(manifestJson([manifestModule('files', bundleContract: null)])),
        ModuleMountRefusal.noBundle,
      );
      expect(
        () => ModuleMountPlan.fromManifest({'modules': 3}, 'files'),
        throwsFormatException,
      );
    });
  });
}
