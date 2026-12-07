import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_ui/stube_ui.dart';

import 'host.dart';

const forbidden = StubeProblem(
  type: 'urn:stube:problem:forbidden',
  title: 'Forbidden',
  status: 403,
  detail: 'This space is private.',
);

void main() {
  testWidgets('problem_view_forbidden_has_no_retry', (tester) async {
    await tester.pumpWidget(
      host(StubeProblemView(problem: forbidden, onRetry: () {})),
    );

    expect(find.text('Forbidden'), findsOneWidget);
    expect(find.text('This space is private.'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.byType(FilledButton), findsNothing);
  });

  testWidgets('problem_view_rate_limited_enables_retry_after_delay', (
    tester,
  ) async {
    var retried = 0;
    await tester.pumpWidget(
      host(
        StubeProblemView(
          problem: const StubeProblem(
            type: 'urn:stube:problem:rate-limited',
            title: 'Too many requests',
            status: 429,
            retryAfter: Duration(seconds: 30),
          ),
          onRetry: () => retried++,
        ),
      ),
    );

    final retry = find.byType(FilledButton);
    expect(retry, findsOneWidget);
    expect(tester.widget<FilledButton>(retry).onPressed, isNull);
    expect(find.textContaining('Retry in'), findsOneWidget);

    await tester.pump(const Duration(seconds: 30));

    expect(tester.widget<FilledButton>(retry).onPressed, isNotNull);
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(retry);
    expect(retried, 1);
  });

  testWidgets('problem_view_shows_trace_id_for_internal', (tester) async {
    await tester.pumpWidget(
      host(
        const StubeProblemView(
          problem: StubeProblem(
            type: 'urn:stube:problem:internal',
            title: 'Something went wrong',
            status: 500,
            extensions: <String, Object?>{'trace_id': 'trace-123'},
          ),
        ),
      ),
    );

    expect(find.text('Trace ID: trace-123'), findsOneWidget);
    expect(find.text('Retry'), findsNothing);
    expect(find.text('Something went wrong'), findsOneWidget);
  });
}
