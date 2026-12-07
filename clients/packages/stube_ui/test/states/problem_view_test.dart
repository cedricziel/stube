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
    var now = DateTime.utc(2026, 12, 7, 8);
    const problem = StubeProblem(
      type: 'urn:stube:problem:rate-limited',
      title: 'Too many requests',
      status: 429,
      retryAfter: Duration(seconds: 30),
    );

    await tester.pumpWidget(
      host(
        StubeProblemView(
          problem: problem,
          onRetry: () => retried++,
          now: () => now,
        ),
      ),
    );

    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNull,
    );
    expect(find.textContaining('Retry in'), findsOneWidget);

    // 29 seconds is not enough, and the countdown reads the clock, not its tick count.
    now = now.add(const Duration(seconds: 29));
    await tester.pump(const Duration(seconds: 29));
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNull,
    );

    now = now.add(const Duration(seconds: 1));
    await tester.pump(const Duration(seconds: 1));
    expect(find.text('Retry'), findsOneWidget);
    await tester.tap(find.byType(FilledButton));
    expect(retried, 1);
  });

  testWidgets('problem_view_restarts_the_countdown_for_a_new_problem', (
    tester,
  ) async {
    var now = DateTime.utc(2026, 12, 7, 8);
    // A fresh instance per answer, as the server's next 429 would be (a `const` one would be
    // canonicalised into the same object and read as a rebuild of the same problem).
    StubeProblem tooMany() => StubeProblem(
      type: 'urn:stube:problem:rate-limited',
      title: 'Too many requests',
      status: 429,
      retryAfter: const Duration(seconds: 30),
    );
    final problems = ValueNotifier<StubeProblem>(tooMany());
    addTearDown(problems.dispose);

    await tester.pumpWidget(
      host(
        ValueListenableBuilder<StubeProblem>(
          valueListenable: problems,
          builder: (context, problem, _) => StubeProblemView(
            problem: problem,
            onRetry: () {},
            now: () => now,
          ),
        ),
      ),
    );

    now = now.add(const Duration(seconds: 30));
    await tester.pump(const Duration(seconds: 30));
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNotNull,
    );

    // Another 429 with the same wait starts its own countdown instead of inheriting zero.
    problems.value = tooMany();
    await tester.pump();

    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNull,
    );
  });

  testWidgets('problem_view_offers_retry_for_an_expired_wait', (tester) async {
    await tester.pumpWidget(
      host(
        StubeProblemView(
          problem: const StubeProblem(
            type: 'urn:stube:problem:rate-limited',
            title: 'Too many requests',
            status: 429,
            retryAfter: Duration(seconds: -1),
          ),
          onRetry: () {},
        ),
      ),
    );

    expect(find.text('Retry'), findsOneWidget);
    expect(
      tester.widget<FilledButton>(find.byType(FilledButton)).onPressed,
      isNotNull,
    );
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
