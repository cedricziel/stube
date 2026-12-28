import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/phone_reports.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

void main() {
  final now = DateTime.utc(2026, 3, 10);
  final report = PhotosPhoneBackup(
    deviceId: '01234567-89ab-4cde-8123-456789abcdef',
    observedMs: now.millisecondsSinceEpoch,
    lastCompletedMs: now
        .subtract(const Duration(hours: 24))
        .millisecondsSinceEpoch,
    completed: false,
    done: 12,
    failed: 1,
    queued: 2,
    skipped: 3,
    unreadShared: 4,
  );

  Widget host(Future<List<PhotosPhoneBackup>> Function() read) => MaterialApp(
    theme: StubeTheme.light(),
    home: Scaffold(
      body: PhoneReports(read: read, now: () => now, localId: report.deviceId),
    ),
  );

  testWidgets('interrupted_phone_shows_recovery', (tester) async {
    await tester.pumpWidget(host(() async => [report]));
    await tester.pumpAndSettle();
    expect(find.textContaining('This phone'), findsOneWidget);
    expect(find.textContaining('The last check stopped early'), findsOneWidget);
    expect(
      find.textContaining('Not fully checked in 24 hours'),
      findsOneWidget,
    );
    expect(find.textContaining('3 skipped'), findsOneWidget);
    expect(find.textContaining('Backup on that phone'), findsOneWidget);
  });

  testWidgets('refresh_finds_first_phone_report', (tester) async {
    var published = false;
    await tester.pumpWidget(host(() async => published ? [report] : []));
    await tester.pumpAndSettle();
    expect(find.text('No phone reports yet'), findsOneWidget);
    published = true;
    await tester.tap(find.text('Refresh'));
    await tester.pumpAndSettle();
    expect(find.textContaining('3 skipped'), findsOneWidget);
  });

  testWidgets('phone_reports_clear_on_denial', (tester) async {
    var denied = false;
    await tester.pumpWidget(
      host(() async {
        if (denied) {
          throw const StubeProblem(
            type: 'urn:stube:problem:forbidden',
            title: 'Access revoked',
            status: 403,
          );
        }
        return [report];
      }),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('3 skipped'), findsOneWidget);
    denied = true;
    await tester.tap(find.text('Refresh'));
    await tester.pumpAndSettle();
    expect(find.textContaining('3 skipped'), findsNothing);
    expect(find.text('Access revoked'), findsOneWidget);
  });
}
