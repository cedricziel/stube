import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/photos_library_status.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

const _forbidden = StubeProblem(
  type: 'urn:stube:problem:forbidden',
  title: 'No access to this library',
  status: 403,
  detail: 'Ask the household owner for access.',
);
const _unavailable = StubeProblem(
  type: 'urn:stube:problem:unavailable',
  title: 'Photos is unavailable',
  status: 503,
  detail: 'Try again in a moment.',
);
const _waiting = StubeProblem(
  type: 'urn:stube:problem:unavailable',
  title: 'Photos is unavailable',
  status: 503,
  retryAfter: Duration(seconds: 30),
);
const _tooLarge = StubeProblem(
  type: 'urn:stube:problem:photos:library-too-large',
  title: 'This library is too large to show',
  status: 503,
  detail: 'Open it from the web app instead.',
);

Widget _host(
  Widget child, {
  Size size = const Size(390, 844),
  double textScale = 1,
}) => MediaQuery(
  data: MediaQueryData(size: size, textScaler: TextScaler.linear(textScale)),
  child: MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(body: child),
  ),
);

Widget _view(
  PhotosLibraryStatus status, {
  VoidCallback? onRetry,
  DateTime Function()? now,
}) => PhotosLibraryStatusView(status: status, onRetry: onRetry, now: now);

final _variants = <String, PhotosLibraryStatus>{
  'loading': const PhotosLibraryLoading(),
  'empty': const PhotosLibraryEmpty(),
  'disabled': const PhotosLibraryDisabled(),
  'denied': const PhotosLibraryDenied(_forbidden),
  'retryable': const PhotosLibraryRetryable(_unavailable),
  'too large': const PhotosLibraryTooLarge(_tooLarge),
};

void main() {
  testWidgets('photos_library_status_loading', (tester) async {
    await tester.pumpWidget(_host(_view(const PhotosLibraryLoading())));

    expect(find.byType(StubeLoading), findsOneWidget);
    expect(find.text('Loading your library'), findsOneWidget);
    expect(find.byType(FilledButton), findsNothing);
  });

  testWidgets('photos_library_status_empty_has_no_action', (tester) async {
    await tester.pumpWidget(
      _host(_view(const PhotosLibraryEmpty(), onRetry: () {})),
    );

    expect(find.text('No photos yet'), findsOneWidget);
    expect(find.byType(ButtonStyleButton), findsNothing);
  });

  testWidgets('photos_library_status_disabled_differs_from_empty', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(_view(const PhotosLibraryDisabled(), onRetry: () {})),
    );

    expect(find.text('Photos is turned off'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
    expect(find.byType(ButtonStyleButton), findsNothing);
  });

  testWidgets('photos_library_status_denied_never_offers_retry', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(_view(const PhotosLibraryDenied(_forbidden), onRetry: () {})),
    );

    expect(find.text('No access to this library'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.byType(ButtonStyleButton), findsNothing);
  });

  testWidgets('photos_library_status_too_large_is_not_empty_or_retryable', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(_view(const PhotosLibraryTooLarge(_tooLarge), onRetry: () {})),
    );

    expect(find.text('This library is too large to show'), findsOneWidget);
    expect(find.text('No photos yet'), findsNothing);
    expect(find.byType(StubeEmptyState), findsNothing);
    expect(find.byType(ButtonStyleButton), findsNothing);
  });

  testWidgets('photos_library_status_retryable_calls_retry_once', (
    tester,
  ) async {
    var retries = 0;
    await tester.pumpWidget(
      _host(
        _view(
          const PhotosLibraryRetryable(_unavailable),
          onRetry: () {
            retries++;
          },
        ),
      ),
    );

    await tester.tap(find.text('Retry'));
    await tester.pump();

    expect(retries, 1);
  });

  testWidgets('photos_library_status_retryable_without_callback_has_no_retry', (
    tester,
  ) async {
    await tester.pumpWidget(
      _host(_view(const PhotosLibraryRetryable(_unavailable))),
    );

    expect(find.text('Retry'), findsNothing);
  });

  testWidgets('photos_library_status_retry_respects_retry_after', (
    tester,
  ) async {
    var retries = 0;
    var clock = DateTime.utc(2026, 1, 1);
    await tester.pumpWidget(
      _host(
        _view(
          const PhotosLibraryRetryable(_waiting),
          onRetry: () => retries++,
          now: () => clock,
        ),
      ),
    );

    expect(find.text('Retry in 30 s'), findsOneWidget);
    await tester.tap(find.byType(FilledButton), warnIfMissed: false);
    expect(retries, 0);

    clock = clock.add(const Duration(seconds: 31));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.text('Retry'));
    expect(retries, 1);

    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('photos_library_status_exposes_accessible_text', (tester) async {
    final handle = tester.ensureSemantics();
    await tester.pumpWidget(
      _host(_view(const PhotosLibraryRetryable(_unavailable), onRetry: () {})),
    );

    expect(find.bySemanticsLabel('Photos is unavailable'), findsOneWidget);
    expect(
      tester.getSemantics(find.widgetWithText(FilledButton, 'Retry')),
      matchesSemantics(
        label: 'Retry',
        isButton: true,
        isEnabled: true,
        isFocusable: true,
        hasEnabledState: true,
        hasTapAction: true,
        hasFocusAction: true,
      ),
    );

    await tester.pumpWidget(_host(_view(const PhotosLibraryLoading())));
    expect(find.bySemanticsLabel('Loading your library'), findsOneWidget);
    handle.dispose();
  });

  for (final entry in _variants.entries) {
    for (final layout in <(String, Size, double)>[
      ('narrow with double text', const Size(320, 568), 2),
      ('phone', const Size(390, 844), 1),
    ]) {
      testWidgets(
        'photos_library_status_${entry.key.replaceAll(' ', '_')}_lays_out_'
        '${layout.$1.replaceAll(' ', '_')}',
        (tester) async {
          var retries = 0;
          await tester.pumpWidget(
            _host(
              _view(entry.value, onRetry: () => retries++),
              size: layout.$2,
              textScale: layout.$3,
            ),
          );

          expect(tester.takeException(), isNull);
          final retry = find.text('Retry');
          if (entry.value is PhotosLibraryRetryable) {
            await tester.ensureVisible(retry);
            await tester.tap(retry);
            expect(retries, 1);
          } else {
            expect(retry, findsNothing);
          }
        },
      );
    }
  }
}
