import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_failure.dart';
import 'package:photos/photos_library_status.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

StubeProblem _problem(
  String type,
  int status, {
  Duration? retryAfter,
  Map<String, Object?> extensions = const {},
}) => StubeProblem(
  type: type,
  title: 'SECRET title /srv/secret',
  status: status,
  detail: 'SECRET detail token=abc',
  extensions: extensions,
  retryAfter: retryAfter,
);

PhotosLibraryFailure _map(Object error, PhotosLibraryRequest request) =>
    photosLibraryFailure(error, request: request);

PhotosLibraryShowStatus _show(Object error, PhotosLibraryRequest request) =>
    _map(error, request) as PhotosLibraryShowStatus;

StubeProblem _problemOf(PhotosLibraryStatus status) => switch (status) {
  PhotosLibraryDenied(:final problem) ||
  PhotosLibraryRetryable(:final problem) ||
  PhotosLibraryTooLarge(:final problem) => problem,
  _ => throw StateError('status carries no problem'),
};

void main() {
  for (final request in PhotosLibraryRequest.values) {
    group('photos_library_failure for ${request.name}', () {
      test('unauthenticated asks for reauthentication', () {
        expect(
          _map(_problem('urn:stube:problem:unauthenticated', 401), request),
          isA<PhotosLibraryReauthenticate>(),
        );
      });

      test('forbidden is denied and clears the library', () {
        final result = _show(
          _problem('urn:stube:problem:forbidden', 403),
          request,
        );
        expect(result.status, isA<PhotosLibraryDenied>());
        expect(result.clearsLibrary, isTrue);
        expect(_problemOf(result.status).title, 'No access to Photos');
        expect(
          _problemOf(result.status).detail,
          'Ask a household admin for access.',
        );
      });

      test('the type wins over the status', () {
        final denied = _show(
          _problem('urn:stube:problem:forbidden', 404),
          request,
        );
        expect(denied.status, isA<PhotosLibraryDenied>());
        final tooLarge = _show(
          _problem('urn:stube:problem:photos:library-too-large', 503),
          request,
        );
        expect(tooLarge.status, isA<PhotosLibraryTooLarge>());
        expect(tooLarge.clearsLibrary, isFalse);
        expect(_problemOf(tooLarge.status).title, 'Library too large');
        expect(
          _problemOf(tooLarge.status).detail,
          'This library has more photos than the app can show.',
        );
      });

      test('rate limited and unavailable are retryable with Retry-After', () {
        for (final (type, status, title) in [
          ('urn:stube:problem:rate-limited', 429, 'Too many requests'),
          ('urn:stube:problem:unavailable', 503, 'Photos is unavailable'),
        ]) {
          final result = _show(
            _problem(type, status, retryAfter: const Duration(seconds: 12)),
            request,
          );
          expect(result.status, isA<PhotosLibraryRetryable>());
          expect(result.clearsLibrary, isFalse);
          final problem = _problemOf(result.status);
          expect(problem.type, type);
          expect(problem.status, status);
          expect(problem.title, title);
          expect(problem.detail, 'Try again in a moment.');
          expect(problem.retryAfter, const Duration(seconds: 12));
        }
      });

      test(
        'unknown problems are retryable, never empty, disabled or denied',
        () {
          for (final type in [
            'urn:stube:problem:internal',
            'about:blank',
            'urn:example:weird',
            'urn:stube:problem:conflict',
          ]) {
            final result = _show(
              _problem(type, 500, retryAfter: const Duration(seconds: 3)),
              request,
            );
            expect(result.status, isA<PhotosLibraryRetryable>(), reason: type);
            final problem = _problemOf(result.status);
            expect(problem.type, type);
            expect(problem.title, 'Something went wrong');
            expect(problem.detail, 'Try again.');
            expect(problem.retryAfter, const Duration(seconds: 3));
          }
        },
      );

      test('a replaced session or generation is ignored', () {
        expect(
          _map(StateError('account session is no longer active'), request),
          isA<PhotosLibraryIgnore>(),
        );
      });

      test('transport errors are retryable and synthetic', () {
        for (final error in <Object>[
          http.ClientException('boom host=10.0.0.1'),
          const SocketException('no route 10.0.0.1'),
          TimeoutException('slow'),
          Exception('anything /srv/secret'),
          'a string',
        ]) {
          final result = _show(error, request);
          expect(result.status, isA<PhotosLibraryRetryable>());
          final problem = _problemOf(result.status);
          expect(problem.type, 'urn:stube:problem:unavailable');
          expect(problem.status, 503);
          expect(problem.title, "Can't reach your server");
          expect(problem.detail, 'Check your connection and try again.');
          expect(problem.extensions, isEmpty);
        }
      });

      test('server text and extensions never reach the status', () {
        final result = _show(
          _problem(
            'urn:stube:problem:unavailable',
            503,
            extensions: {
              'trace_id': 'abc-123',
              'path': '/srv/secret',
              'trace_id_bad': 'x',
            },
          ),
          request,
        );
        final problem = _problemOf(result.status);
        expect(problem.extensions, {'trace_id': 'abc-123'});
        expect('${problem.title}${problem.detail}', isNot(contains('SECRET')));
      });

      test('an invalid trace id is dropped', () {
        for (final bad in <Object?>['x y', 'a' * 200, 7, null, '', 'a/b']) {
          final result = _show(
            _problem(
              'urn:stube:problem:unavailable',
              503,
              extensions: {'trace_id': bad},
            ),
            request,
          );
          expect(_problemOf(result.status).extensions, isEmpty, reason: '$bad');
        }
      });
    });
  }

  test(
    'a not-found month revalidates the index, a not-found index is disabled',
    () {
      final missing = _problem('urn:stube:problem:not-found', 404);
      expect(
        _map(missing, PhotosLibraryRequest.month),
        isA<PhotosLibraryRefreshIndex>(),
      );
      final index = _show(missing, PhotosLibraryRequest.bucketIndex);
      expect(index.status, isA<PhotosLibraryDisabled>());
      expect(index.clearsLibrary, isTrue);
    },
  );

  for (final request in PhotosLibraryRequest.values) {
    test('a conflict is retryable with app-owned about:blank copy', () {
      final result = _show(
        _problem(
          'urn:stube:problem:conflict',
          409,
          retryAfter: const Duration(seconds: 4),
          extensions: {'trace_id': 'abc-123', 'path': '/srv/secret'},
        ),
        request,
      );
      expect(result.status, isA<PhotosLibraryRetryable>());
      expect(result.clearsLibrary, isFalse);
      final problem = _problemOf(result.status);
      expect(problem.type, 'about:blank');
      expect(problem.status, 409);
      expect(problem.title, 'Your library changed');
      expect(problem.detail, 'Try again to load the latest version.');
      expect(problem.retryAfter, const Duration(seconds: 4));
      expect(problem.extensions, {'trace_id': 'abc-123'});
    });
  }

  group('photos_library_failure retry matches what the view renders', () {
    Future<void> show(
      WidgetTester tester,
      PhotosLibraryStatus status,
      VoidCallback retry,
    ) {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearAllTestValues);
      return tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: PhotosLibraryStatusView(status: status, onRetry: retry),
          ),
        ),
      );
    }

    final retryables = <String, Object>{
      'unknown type': _problem('urn:example:weird', 500),
      'internal': _problem('urn:stube:problem:internal', 500),
      'about:blank': _problem('about:blank', 502),
      'unavailable': _problem('urn:stube:problem:unavailable', 503),
      'rate limited': _problem('urn:stube:problem:rate-limited', 429),
      'conflict': _problem('urn:stube:problem:conflict', 409),
      'transport': http.ClientException('offline'),
    };
    for (final request in PhotosLibraryRequest.values) {
      for (final entry in retryables.entries) {
        testWidgets('${request.name} ${entry.key} shows a working Retry', (
          tester,
        ) async {
          final result = _show(entry.value, request);
          expect(result.status, isA<PhotosLibraryRetryable>());
          var retries = 0;
          await show(tester, result.status, () => retries++);

          final retry = find.widgetWithText(FilledButton, 'Retry');
          expect(retry, findsOneWidget);
          await tester.tap(retry);
          expect(retries, 1);
          expect(tester.takeException(), isNull);
        });
      }
    }

    testWidgets('a rate limit with a future Retry-After still shows Retry', (
      tester,
    ) async {
      final result = _show(
        _problem(
          'urn:stube:problem:rate-limited',
          429,
          retryAfter: const Duration(seconds: 30),
        ),
        PhotosLibraryRequest.month,
      );
      await show(tester, result.status, () {});

      expect(find.textContaining('Retry'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    });

    testWidgets('denied, too large and disabled show no Retry', (tester) async {
      final statuses = <PhotosLibraryStatus>[
        _show(
          _problem('urn:stube:problem:forbidden', 403),
          PhotosLibraryRequest.month,
        ).status,
        _show(
          _problem('urn:stube:problem:photos:library-too-large', 503),
          PhotosLibraryRequest.month,
        ).status,
        _show(
          _problem('urn:stube:problem:not-found', 404),
          PhotosLibraryRequest.bucketIndex,
        ).status,
      ];
      for (final status in statuses) {
        await show(tester, status, () {});
        expect(find.textContaining('Retry'), findsNothing);
        expect(find.bySubtype<ButtonStyleButton>(), findsNothing);
      }
    });
  });

  for (final request in PhotosLibraryRequest.values) {
    testWidgets('photos_library_failure_${request.name}_statuses_lay_out', (
      tester,
    ) async {
      tester.view.physicalSize = const Size(320, 640);
      tester.view.devicePixelRatio = 1;
      tester.platformDispatcher.textScaleFactorTestValue = 2;
      addTearDown(tester.view.reset);
      addTearDown(tester.platformDispatcher.clearAllTestValues);

      final errors = <Object>[
        _problem('urn:stube:problem:forbidden', 403),
        _problem('urn:stube:problem:photos:library-too-large', 503),
        _problem('urn:stube:problem:rate-limited', 429),
        _problem('urn:stube:problem:unavailable', 503),
        _problem('urn:stube:problem:internal', 500),
        _problem('urn:stube:problem:not-found', 404),
        http.ClientException('offline'),
      ];
      for (final error in errors) {
        final result = _map(error, request);
        if (result is! PhotosLibraryShowStatus) continue;
        await tester.pumpWidget(
          MaterialApp(
            theme: StubeTheme.light(),
            home: Scaffold(
              body: PhotosLibraryStatusView(
                status: result.status,
                onRetry: () {},
              ),
            ),
          ),
        );
        expect(tester.takeException(), isNull, reason: '$error');
        expect(
          find.bySubtype<ButtonStyleButton>(),
          result.status is PhotosLibraryRetryable
              ? findsOneWidget
              : findsNothing,
          reason: '$error',
        );
        expect(find.text('No photos yet'), findsNothing, reason: '$error');
      }
    });
  }
}
