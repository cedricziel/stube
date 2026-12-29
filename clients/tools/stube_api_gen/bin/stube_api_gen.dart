import 'dart:convert';
import 'dart:io';

import 'package:stube_api_gen/stube_api_gen.dart';

void main(List<String> arguments) {
  if (arguments.length < 2 || arguments.length > 3) {
    stderr.writeln(
      'usage: stube_api_gen <openapi.json> <dart-directory> '
      '[<swift-directory>]',
    );
    exitCode = 64;
    return;
  }
  final document = jsonDecode(File(arguments[0]).readAsStringSync());
  if (document is! Map<String, Object?>) {
    stderr.writeln('stube_api_gen: the document is not a JSON object');
    exitCode = 1;
    return;
  }
  try {
    final output = Directory(arguments[1])..createSync(recursive: true);
    File('${output.path}/models.dart').writeAsStringSync(emitModels(document));
    for (final entry in emitOperations(document, strict: true).entries) {
      File('${output.path}/${entry.key}').writeAsStringSync(entry.value);
    }
    if (arguments.length == 3) {
      final swift = Directory(arguments[2])..createSync(recursive: true);
      for (final entry in emitSwift(document).entries) {
        File('${swift.path}/${entry.key}').writeAsStringSync(entry.value);
      }
    }
  } on UnsupportedSchema catch (error) {
    stderr.writeln('stube_api_gen: $error');
    exitCode = 1;
  }
}
