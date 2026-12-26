import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/mac_edit_page.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/desktop_folder.dart';
import 'package:stube_core/offline_draft.dart';
import 'package:stube_core/reviewed_edit.dart';
import 'package:stube_core/upload.dart';
import 'package:stube_ui/stube_ui.dart';

import '../../../packages/stube_core/test/support/abort_aware_client.dart';
import '../../../packages/stube_core/test/support/fake_upload_server.dart';
import '../../../packages/stube_core/test/support/review_home.dart';
import 'support/fixture.dart';

const _folder = 'stube:files:folder:00000000-0000-4000-8000-000000000002';
const _file = 'stube:files:file:00000000-0000-4000-8000-000000000003';

class _Wire extends http.BaseClient {
  _Wire(this.files, this.uploads);
  final http.Client files;
  final FakeUploadServer uploads;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) =>
      (request.url.path.startsWith('/api/v1/') ? uploads.client : files).send(
        request,
      );
}

void main() {
  for (final scenario in [
    'account',
    'household',
    'stale session',
    'binding',
    'substitution',
    'rename',
    'send',
    'stop',
  ]) {
    testWidgets('mac_consent_to_controller_$scenario', (tester) async {
      final phone = await real(tester, Phone.create);
      addTearDown(phone.dispose);
      final session = (await real(tester, phone.seed))!;
      final scope = (
        account: session.record.accountKey,
        household: scenario == 'stale session'
            ? 'old household'
            : session.tokens.household!,
        binding: '7:81',
      );
      var current = scope;
      var identity = '7:83';
      var destination = 'Travel';
      final bytes = Uint8List.fromList([2]);
      final EditConsent displayed = (
        scope: scope,
        destination: destination,
        review: (
          folder: _folder,
          identity: identity,
          hash: digest(bytes),
          document: (
            id: _file,
            name: 'Trip.txt',
            hash: digest([1]),
            version: 3,
          ),
        ),
      );
      final uploads = FakeUploadServer();
      final held = Completer<http.StreamedResponse?>();
      if (scenario == 'stop') {
        uploads.intercept = (request) =>
            request.method == 'PATCH' ? held.future : null;
      }
      var checks = 0;
      var writes = 0;
      final files = MockClient((request) async {
        final path = request.url.path;
        http.Response json(Object value) => http.Response(
          jsonEncode(value),
          200,
          headers: {'content-type': 'application/json'},
        );
        final listing = reviewHome(path, _folder, destination);
        if (listing != null) return listing;
        if (request.method == 'GET') {
          return json({
            'id': _file,
            'parent': _folder,
            'kind': 'file',
            'origin': 'managed',
            'name': 'Trip.txt',
            'content_version': writes == 0 ? 3 : 4,
            'blake3': digest([writes == 0 ? 1 : 2]),
          });
        }
        expect(request.method, 'PUT');
        final body = jsonDecode(request.body) as Map;
        if (body.containsKey('check')) {
          checks++;
          return http.Response('', 204);
        }
        expect(body['guarded'], {
          'name': 'Trip.txt',
          'parent': _folder.split(':').last,
          'blob': digest(bytes),
        });
        writes++;
        return json({});
      });
      final source = DesktopFolder.forSession(
        session,
        httpClient: AbortAwareClient(_Wire(files, uploads)),
        isCurrent: () => true,
        onAuthenticationFailure: (_) async {},
      );
      ReviewedEdit? attempt;
      EditOutcome? result;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: MacEditPage(
            consent: displayed,
            close: () {},
            stop: () => attempt?.stop(),
            send: (approved, progress) async {
              attempt = source.reviewedEdit(
                approved: approved,
                current: () => current,
                base: phone.support,
                store: InMemoryUploadStateStore(),
                onProgress: progress,
                read: () async =>
                    (name: 'Trip.txt', identity: identity, bytes: bytes),
              );
              return result = await attempt!.attempt();
            },
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Trip.txt'), findsOneWidget);
      expect(find.text('Home / Travel'), findsOneWidget);
      switch (scenario) {
        case 'account':
          current = (
            account: 'other',
            household: scope.household,
            binding: scope.binding,
          );
        case 'household':
          current = (
            account: scope.account,
            household: 'other',
            binding: scope.binding,
          );
        case 'binding':
          current = (
            account: scope.account,
            household: scope.household,
            binding: 'other',
          );
        case 'substitution':
          identity = '7:84';
        case 'rename':
          destination = 'Moved';
      }
      await tester.tap(find.text('Send'));
      if (scenario == 'stop') {
        await settleOrFail(
          tester,
          done: () => uploads.requests('PATCH').isNotEmpty,
          what: 'append',
        );
        await tester.tap(find.text('Stop'));
      }
      await settleOrFail(
        tester,
        done: () => result != null,
        what: 'controller result',
      );
      await tester.pumpAndSettle();
      if (scenario == 'send') {
        expect(result, EditOutcome.verified);
        expect(find.textContaining('matches'), findsOneWidget);
        expect(checks, 1);
        expect(uploads.requests('PATCH').single.body, bytes);
        expect(writes, 1);
      } else {
        expect(writes, 0);
        if (scenario == 'stop') {
          held.complete(null);
          expect(result, EditOutcome.retained);
          expect(find.textContaining('could not confirm'), findsOneWidget);
          expect(
            (await real(
              tester,
              () => OfflineDraft.restore(phone.support),
            ))!.matches(bytes),
            isTrue,
          );
        } else {
          expect(checks, 0);
          expect(uploads.seen, isEmpty);
        }
      }
    });
  }
}
