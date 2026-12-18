import 'dart:convert';

import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

void main() {
  // The body GET /api/v1/me/households answers, as the server writes it
  // (server/crates/stube-identity/tests/api_me.rs::current_household_flagged).
  const wire = '''
{
  "items": [
    {"id": "stube:core:household:01a26f42-61de-7532-a567-24ef9be60008", "name": "A", "role": "admin", "current": true},
    {"id": "stube:core:household:01a26f42-61de-7532-a567-24ef9be60009", "name": "B", "role": "guest", "current": false}
  ],
  "next_cursor": null
}
''';

  test('listMyHouseholds decodes the households with role and current', () {
    final listed = MyHouseholds.fromJson(
      jsonDecode(wire) as Map<String, dynamic>,
    );

    expect(listed.items.map((h) => h.name), ['A', 'B']);
    expect(listed.items.map((h) => h.role), ['admin', 'guest']);
    expect(listed.items.map((h) => h.current), [true, false]);
    expect(
      listed.items.first.id,
      'stube:core:household:01a26f42-61de-7532-a567-24ef9be60008',
    );
    expect(listed.nextCursor, isNull);
  });
}
