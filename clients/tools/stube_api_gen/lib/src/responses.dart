import 'dart:convert';

import 'document.dart';

/// Whether [operation] has more than one success (2xx) response whose bodies differ.
///
/// The emitter types a method by its first success response; with differing bodies that
/// type would be wrong for the others (a `204` has nothing to decode). The emitter and the
/// guard share this rule: such an operation returns nothing, and only when it is excepted.
bool hasMixedSuccessResponses(Map<String, Object?> operation) {
  final responses = objectAt(operation, 'responses');
  final bodies = <String>{
    for (final entry in responses.entries)
      if (entry.key.startsWith('2'))
        jsonEncode(
          entry.value is Map
              ? objectAt(entry.value! as Map<String, Object?>, 'content')
              : {},
        ),
  };
  return bodies.length > 1;
}
