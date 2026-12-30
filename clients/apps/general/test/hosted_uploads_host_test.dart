// The host that gives a finished PDF share to a hosted module as upload claims (mobile-apps task
// 26.2e, amendment A19), driven alone: what it accepts, what it hands over and what it refuses.
// The shell's side of the same change is in `shared_uploads_shell_test.dart`.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/sharing/hosted_uploads_host.dart';
import 'package:general/sharing/share_review.dart';
import 'package:general/sharing/shared_files.dart';
import 'package:general/sharing/shared_uploads_host.dart';
import 'package:general/texts/transfers_texts.dart';
import 'package:stube_module/stube_module.dart'
    show ModuleHostRegistry, UploadsHandoff;

import 'share_review_test.dart'
    show FakeHost, FakeSource, done, filesTarget, manifestWith, pdf;
import 'support/household_server.dart';

final _claimEnds = DateTime.utc(2026, 12, 19, 10, 30);

SharedUploadsHandoff handoff({
  String module = 'files',
  String household = homeId,
  List<SharedUpload>? uploads,
}) => SharedUploadsHandoff(
  moduleId: module,
  path: '/save',
  householdId: household,
  uploads:
      uploads ??
      [
        SharedUpload(
          name: 'report.pdf',
          type: 'application/pdf',
          blake3: 'a' * 64,
          size: 12,
          claimExpiresAt: _claimEnds,
          uploadId: 'upload-secret',
        ),
      ],
);

Map<String, Object?> manifest({
  String contract = '^1.3',
  List<Object> targets = const [filesTarget],
  bool authorized = true,
}) => {
  'build': 'b1',
  'contract': '1.3.0',
  'household': {'id': homeId, 'name': 'Flat'},
  'import_map': {'imports': <String, Object?>{}},
  'modules': [
    {
      'id': 'files',
      'version': '0.1.0',
      'authorized': authorized,
      'surface': {
        'nav': {'name': 'Files', 'icon': 'folder'},
        'routes': filesRoutes,
        'open_with': <Object>[],
        'share_targets': targets,
      },
      'bundle': {
        'entry': '/ui/modules/files/index.js',
        'css': <String>[],
        'contract': contract,
        'runtime': 'shared',
        'windows': {'multi': true},
        'backgrounds': <Object>[],
        'accepts': <String>[],
      },
      'content_reads': <String>[],
    },
  ],
  'system_apps': <String>[],
};

void main() {
  group('the host alone', () {
    late List<UploadsHandoff> delivered;
    late bool delivery;
    late String household;
    late DateTime clock;
    late HostedUploadsHost host;

    setUp(() {
      delivered = [];
      delivery = true;
      household = homeId;
      clock = DateTime.utc(2026, 12, 19, 10);
      host = HostedUploadsHost(
        accountId: 'stube:core:account:me',
        registry: ModuleHostRegistry(const []),
        hostedModules: const {'files'},
        isCurrent: (h) => h == household,
        deliver: (h) async {
          delivered.add(h);
          return delivery;
        },
        now: () => clock,
      );
    });

    test('a_web_module_with_a_1_3_bundle_and_the_route_takes_a_share', () {
      expect(host.accepts(manifest(), 'files', '/save'), isTrue);
    });

    test('a_bundle_that_does_not_read_claims_is_not_asked', () {
      for (final contract in ['^1', '^1.2', '^1.1.0']) {
        expect(
          host.accepts(manifest(contract: contract), 'files', '/save'),
          isFalse,
          reason: contract,
        );
      }
    });

    test('a_route_the_manifest_does_not_list_or_an_unauthorized_module_is_not_asked', () {
      expect(
        host.accepts(manifest(targets: const []), 'files', '/save'),
        isFalse,
      );
      expect(host.accepts(manifest(), 'files', '/other'), isFalse);
      expect(
        host.accepts(manifest(authorized: false), 'files', '/save'),
        isFalse,
      );
    });

    test('a_module_the_app_does_not_host_as_web_is_not_asked', () {
      expect(host.accepts(manifest(), 'notes', '/save'), isFalse);
    });

    test('a_manifest_that_cannot_be_read_accepts_nothing', () {
      expect(host.accepts(const {'modules': 3}, 'files', '/save'), isFalse);
    });

    test('claims_have_five_fields_and_never_the_upload_id', () async {
      expect(await host.receive(handoff()), isTrue);
      final given = delivered.single;
      expect(given.accountId, 'stube:core:account:me');
      expect(given.householdId, homeId);
      expect(given.moduleId, 'files');
      expect(given.path, '/save');
      final json = given.claims.single.toJson();
      expect(json.keys, {'name', 'type', 'blake3', 'size', 'claimExpiresAt'});
      expect(jsonEncode(json), isNot(contains('upload-secret')));
    });

    test('another_household_than_the_active_one_gets_nothing', () async {
      household = cabinId;
      expect(await host.receive(handoff()), isFalse);
      expect(delivered, isEmpty);
    });

    test(
      'a_claim_about_to_lapse_is_refused_before_the_module_is_touched',
      () async {
        clock = _claimEnds.subtract(const Duration(seconds: 30));
        expect(await host.receive(handoff()), isFalse);
        clock = _claimEnds.subtract(const Duration(seconds: 31));
        expect(await host.receive(handoff()), isTrue);
        expect(delivered, hasLength(1));
      },
    );

    test('no_uploads_and_a_module_that_is_not_hosted_get_nothing', () async {
      expect(await host.receive(handoff(uploads: const [])), isFalse);
      expect(await host.receive(handoff(module: 'notes')), isFalse);
      expect(delivered, isEmpty);
    });

    test('a_module_that_cannot_show_the_route_says_so', () async {
      delivery = false;
      expect(await host.receive(handoff()), isFalse);
    });
  });

  group('the review of a claim that lapsed', () {
    late Directory temp;
    late FakeHost host;
    late DateTime clock;

    setUp(() {
      temp = Directory.systemTemp.createTempSync('share-lapse');
      host = FakeHost();
      clock = DateTime.utc(2026, 12, 19, 9);
    });
    tearDown(() => temp.deleteSync(recursive: true));

    ShareReview review(FakeSource source) => ShareReview(
      offer: SharedFilesOffer(
        source,
        const SharedFilesAnnouncement(generation: 1, count: 1),
      ),
      householdId: homeId,
      readManifest: () async => manifestWith([filesTarget]),
      host: host,
      uploader: ({
        required itemKey,
        required blake3,
        required size,
        required source,
        cancel,
      }) async => done(blake3, size),
      isCurrent: () => true,
      now: () => clock,
    );

    test(
      'a_claim_that_lapsed_while_the_module_was_busy_asks_to_share_again',
      () async {
        final source = FakeSource(temp, [pdf('one')]);
        final r = review(source);
        await r.load();
        host.accepting = false;
        await r.send();
        expect(r.step, ShareReviewStep.stopped);
        expect(r.canSend, isTrue, reason: 'busy is worth trying again');

        clock = DateTime.utc(2031).subtract(const Duration(seconds: 10));
        await r.send();

        expect(r.step, ShareReviewStep.stopped);
        expect(r.canSend, isFalse, reason: 'the copy is gone: share it again');
        expect(
          r.message(const EnglishTransfersTexts()),
          contains('Share the file again'),
        );
        expect(
          host.received,
          hasLength(1),
          reason: 'the module was not asked again',
        );
      },
    );

    test('a_claim_that_still_lasts_is_handed_over_on_retry', () async {
      final source = FakeSource(temp, [pdf('one')]);
      final r = review(source);
      await r.load();
      host.accepting = false;
      await r.send();
      host.accepting = true;
      await r.send();

      expect(r.step, ShareReviewStep.done);
      expect(host.received, hasLength(2));
    });
  });
}
