import 'dart:io';

import 'package:dart_style/dart_style.dart';
import 'package:stube_api_gen/stube_api_gen.dart';

import '../test/documents.dart';

void main() {
  final outputs = <String, Map<String, Object?>>{
    'nullable_ref_oneof': nullableRefOneof,
    'externally_tagged_enum': externallyTaggedEnum,
    'internally_tagged_enum': internallyTaggedEnum,
    'nullable_primitive': nullablePrimitive,
    'string_enum': stringEnum,
    'patch_tristate': patchTristate,
    'no_patch': noPatch,
  };
  final formatter = DartFormatter(
    languageVersion: DartFormatter.latestLanguageVersion,
  );
  final directory = Directory('test/golden')..createSync(recursive: true);
  for (final entry in outputs.entries) {
    File('${directory.path}/${entry.key}.dart')
        .writeAsStringSync(formatter.format(emitModels(entry.value)));
  }
  for (final entry in emitOperations(operationsDocument).entries) {
    final name = entry.key.replaceAll('.dart', '');
    File('${directory.path}/operations_$name.txt')
        .writeAsStringSync(formatter.format(entry.value));
  }
}
