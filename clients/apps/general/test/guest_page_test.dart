import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/guest_page.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/german_screen.dart';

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

  for (final (language, said) in [
    (
      StubeLanguage.english,
      "This request can't take any more files right now. "
          'Tell the person who sent you the link.',
    ),
    (
      StubeLanguage.german,
      'Diese Anfrage kann gerade keine weiteren Dateien annehmen. '
          'Sag der Person Bescheid, die dir den Link geschickt hat.',
    ),
    (
      StubeLanguage.germanFormal,
      'Diese Anfrage kann gerade keine weiteren Dateien annehmen. '
          'Sagen Sie der Person Bescheid, die Ihnen den Link geschickt hat.',
    ),
  ]) {
    testWidgets('a_full_request_says_so_in_${language.name}', (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (context, child) => StubeLanguageScope(
            language: language,
            chosen: language,
            child: child!,
          ),
          home: StubeTranslated(
            child: GuestPage(
              client: MockClient(
                (request) async => request.url.path.endsWith('/$_folder')
                    ? http.Response('{"scope":"instance"}', 507)
                    : http.Response(
                        jsonEncode({
                          'submission_url':
                              '/api/files/v1/submissions/$_folder',
                          'access_token': 'guest',
                        }),
                        200,
                      ),
              ),
              paste: () async => 'https://home.test/s/#$_secret',
              pick: () async => (name: 'form.pdf', bytes: [1, 2]),
            ),
          ),
        ),
      );
      Future<void> next() async {
        await tester.tap(find.byType(FilledButton));
        await tester.pump();
        await tester.runAsync(() => Future<void>.delayed(Duration.zero));
        await tester.pumpAndSettle();
      }

      // Paste, confirm the server, choose and send.
      await next();
      await next();
      await next();
      await next();
      expect(find.text(said), findsOneWidget);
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
  for (final (language, scale) in [
    (StubeLanguage.german, 1.0),
    (StubeLanguage.germanFormal, 2.0),
  ]) {
    testWidgets('sending_as_a_guest_is_in_${language.name}', (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      var link = '';
      var answer = 400;
      await tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(context)
                .copyWith(textScaler: TextScaler.linear(scale)),
            child: StubeLanguageScope(
              language: language,
              chosen: language,
              child: child!,
            ),
          ),
          home: StubeTranslated(
            child: GuestPage(
              client: MockClient((request) async {
                return request.url.path.endsWith('/$_folder')
                    ? http.Response('', answer)
                    : http.Response(
                        jsonEncode({
                          'submission_url':
                              '/api/files/v1/submissions/$_folder',
                          'access_token': 'guest',
                        }),
                        200,
                      );
              }),
              paste: () async => link,
              pick: () async => (name: 'form.pdf', bytes: [1, 2]),
            ),
          ),
        ),
      );
      final formal = language == StubeLanguage.germanFormal;
      Future<void> tap(String label) async {
        await tester.ensureVisible(find.text(label));
        await tester.pump();
        await tester.tap(find.text(label));
        await tester.pump();
        await tester.runAsync(() => Future<void>.delayed(Duration.zero));
        await tester.pumpAndSettle();
        expectGerman(tester, formal: formal);
      }

      expectGerman(tester, formal: formal);
      await tap('Link einfügen');
      expect(find.textContaining('beginnt mit https'), findsOneWidget);
      link = 'https://home.test/s/#$_secret';
      await tap('Link einfügen');
      await tap('Server bestätigen');
      await tap('Datei wählen');
      await tap('Datei senden');
      expect(find.textContaining('nimmt diese Datei nicht an'), findsOneWidget);
      await tap('Datei wählen');
      answer = 503;
      await tap('Datei senden');
      expect(find.textContaining('noch nicht bestätigt'), findsOneWidget);
      answer = 204;
      await tap('Noch einmal senden');
      expect(find.text('Datei angekommen'), findsOneWidget);
      expect(find.text('Fertig'), findsOneWidget);
    });
  }
}
