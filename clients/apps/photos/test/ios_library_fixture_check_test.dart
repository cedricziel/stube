import 'dart:convert';

import 'package:crypto/crypto.dart';
import 'package:flutter_test/flutter_test.dart';

import 'ios_library_fixture_check.dart';

String fingerprint(String id) => sha256.convert(utf8.encode(id)).toString();

void main() {
  test('matches_exact_fixture_ids', () {
    expect(
      matchesExactFixtureIds(
        ['fixture-a', 'fixture-b'],
        [fingerprint('fixture-b'), fingerprint('fixture-a')],
      ),
      isTrue,
    );
  });

  test('equal_count_with_wrong_selection_does_not_match', () {
    expect(
      matchesExactFixtureIds(
        ['fixture-a', 'wrong-fixture'],
        [fingerprint('fixture-a'), fingerprint('fixture-b')],
      ),
      isFalse,
    );
  });

  test('duplicate_and_malformed_fingerprints_do_not_match', () {
    final value = fingerprint('fixture-a');
    expect(
      matchesExactFixtureIds(['fixture-a', 'fixture-a'], [value, value]),
      isFalse,
    );
    expect(matchesExactFixtureIds(['fixture-a'], ['not-a-sha256']), isFalse);
    expect(matchesExactFixtureIds(['fixture-a'], const []), isFalse);
  });

  test('duplicate_observed_ids_do_not_match_distinct_expected_fixtures', () {
    expect(
      matchesExactFixtureIds(
        ['fixture-a', 'fixture-a'],
        [fingerprint('fixture-a'), fingerprint('fixture-b')],
      ),
      isFalse,
    );
  });
}
