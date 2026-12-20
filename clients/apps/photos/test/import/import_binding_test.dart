// The import binding of the shown session (photos-share-import 4.4c): from the token's household
// only, none while it is blank, and a generation that moves with the session or its household.

import 'package:flutter_test/flutter_test.dart';
import 'package:photos/import/import_binding.dart';

import 'support.dart' show ada;

void main() {
  final session = Object();

  test('the token\'s household is the binding\'s household', () {
    final stamp = ImportBinding().stamp(
      session: session,
      scope: ada,
      household: 'h1',
    );

    expect(stamp!.household, 'h1');
    expect(stamp.scope, ada);
  });

  for (final blank in <String?>[null, '', '   ']) {
    test(
      'a household of ${blank == null ? 'null' : "'$blank'"} is no binding',
      () {
        expect(
          ImportBinding().stamp(session: session, scope: ada, household: blank),
          isNull,
        );
      },
    );
  }

  test('the household is trimmed', () {
    expect(
      ImportBinding()
          .stamp(session: session, scope: ada, household: ' h1 ')!
          .household,
      'h1',
    );
  });

  test('the same session and household are the same binding every time', () {
    final b = ImportBinding();
    final first = b.stamp(session: session, scope: ada, household: 'h1');

    expect(b.stamp(session: session, scope: ada, household: 'h1'), first);
    expect(b.stamp(session: session, scope: ada, household: 'h1'), first);
  });

  test('another household is another binding', () {
    final b = ImportBinding();
    final first = b.stamp(session: session, scope: ada, household: 'h1');

    final second = b.stamp(session: session, scope: ada, household: 'h2');

    expect(second, isNot(first));
    expect(second!.tokenGeneration, greaterThan(first!.tokenGeneration));
  });

  test('another session of the same household is another binding', () {
    final b = ImportBinding();
    final first = b.stamp(session: session, scope: ada, household: 'h1');

    final second = b.stamp(session: Object(), scope: ada, household: 'h1');

    expect(second, isNot(first));
  });

  test('going back to an earlier household is not the earlier binding', () {
    final b = ImportBinding();
    final first = b.stamp(session: session, scope: ada, household: 'h1');
    b.stamp(session: session, scope: ada, household: 'h2');

    expect(
      b.stamp(session: session, scope: ada, household: 'h1'),
      isNot(first),
    );
  });

  test('a household that goes away and returns is another binding', () {
    final b = ImportBinding();
    final first = b.stamp(session: session, scope: ada, household: 'h1');
    expect(b.stamp(session: session, scope: ada, household: null), isNull);

    expect(
      b.stamp(session: session, scope: ada, household: 'h1'),
      isNot(first),
    );
  });
}
