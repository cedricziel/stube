import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/guest_page.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

const _secret = 'abcdefghijklmnopqrstuvwxyz0123456789_abcdef';
const _folder = '0190aa00-0000-7000-8000-000000000002';

void main() {
  for (final paste in [true, false]) {
    final action = paste ? 'Paste request link' : 'Choose file';
    testWidgets('a press started on $action cannot confirm the next step', (
      tester,
    ) async {
      final calls = <http.Request>[];
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: GuestPage(
            client: MockClient((request) async {
              calls.add(request);
              return http.Response(
                jsonEncode({
                  'submission_url': '/api/files/v1/submissions/$_folder',
                  'access_token': 'guest',
                }),
                200,
              );
            }),
            paste: () async => 'https://home.test/s/#$_secret',
            pick: () async => (name: 'form.pdf', bytes: [1, 2]),
          ),
        ),
      );
      if (!paste) {
        await tester.tap(find.text('Paste request link'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Confirm server'));
        await tester.pump();
        await tester.runAsync(() => Future<void>.delayed(Duration.zero));
        await tester.pumpAndSettle();
      }
      final target = find.text(action);
      await tester.tap(target);
      await tester.idle();
      final press = await tester.startGesture(tester.getCenter(target));
      await tester.pump();
      await press.up();
      await tester.pumpAndSettle();
      expect(calls, hasLength(paste ? 0 : 1));
      expect(find.text(paste ? 'Confirm server' : 'Send file'), findsOneWidget);
    });
  }

  for (final status in [204, 401, 403, 404, 503]) {
    testWidgets('review before sending, receipt only on success ($status)', (
      tester,
    ) async {
      final calls = <http.Request>[];
      var picks = 0;
      final client = MockClient((r) async {
        calls.add(r);
        if (calls.length == 1) {
          return http.Response(
            jsonEncode({
              'submission_url': '/api/files/v1/submissions/$_folder',
              'access_token': 'guest',
            }),
            200,
          );
        }
        return http.Response('', calls.length == 3 ? 204 : status);
      });
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: GuestPage(
            client: client,
            paste: () async => 'https://home.test/s/#$_secret',
            pick: () async =>
                ++picks == 1 ? null : (name: 'form.pdf', bytes: [1, 2]),
          ),
        ),
      );
      Future<void> tap(String label) async {
        await tester.tap(find.text(label));
        await tester.pump();
        await tester.runAsync(() => Future<void>.delayed(Duration.zero));
        await tester.pumpAndSettle();
      }

      Future<void> replayBeforeRedraw(String label) async {
        final callback = tester
            .widget<FilledButton>(find.widgetWithText(FilledButton, label))
            .onPressed!;
        callback();
        await tester.idle();
        callback();
        await tester.pumpAndSettle();
      }

      await replayBeforeRedraw('Paste request link');
      expect(find.textContaining(_secret), findsNothing);
      expect(find.text('https://home.test'), findsOneWidget);
      expect(calls, isEmpty);
      await tap('Confirm server');
      expect(find.textContaining(_folder), findsOneWidget);
      await tap('Choose file');
      expect(find.text('Send file'), findsNothing);
      await replayBeforeRedraw('Choose file');
      expect(find.textContaining('form.pdf'), findsOneWidget);
      expect(calls, hasLength(1));
      await tap('Send file');
      expect(calls.last.bodyBytes, [1, 2]);
      expect(
        find.text('File received'),
        status == 204 ? findsOneWidget : findsNothing,
      );
      if (status == 503) {
        await tap('Retry send');
        expect(
          calls[2].headers['idempotency-key'],
          calls[1].headers['idempotency-key'],
        );
        expect(find.text('File received'), findsOneWidget);
      } else if (status != 204) {
        expect(find.textContaining('unavailable'), findsOneWidget);
      }
      expect(find.text('Send file'), findsNothing);
    });
  }

  testWidgets('a picker read error offers choosing again without uploading', (
    tester,
  ) async {
    final calls = <http.Request>[];
    var picks = 0;
    await tester.pumpWidget(
      MaterialApp(
        theme: StubeTheme.light(),
        home: GuestPage(
          client: MockClient((request) async {
            calls.add(request);
            return http.Response(
              jsonEncode({
                'submission_url': '/api/files/v1/submissions/$_folder',
                'access_token': 'guest',
              }),
              200,
            );
          }),
          paste: () async => 'https://home.test/s/#$_secret',
          pick: () async {
            if (++picks == 1) throw FileSystemException();
            return (name: 'form.pdf', bytes: [1, 2]);
          },
        ),
      ),
    );
    Future<void> tap(String label) async {
      await tester.tap(find.text(label));
      await tester.pump();
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      await tester.pumpAndSettle();
    }

    await tap('Paste request link');
    await tap('Confirm server');
    await tap('Choose file');
    expect(
      find.text('Could not read the link or file. Try again.'),
      findsOneWidget,
    );
    expect(find.text('Choose file'), findsOneWidget);
    expect(find.text('Send file'), findsNothing);
    expect(calls, hasLength(1));

    await tap('Choose file');
    expect(find.textContaining('form.pdf'), findsOneWidget);
    expect(find.text('Send file'), findsOneWidget);
    expect(calls, hasLength(1));
  });
}
