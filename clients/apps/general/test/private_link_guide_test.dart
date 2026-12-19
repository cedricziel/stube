import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_link.dart';
import 'package:general/private_link.dart';

/// The guide's example is the link Hub accepts (mobile-apps task 26.1b).
void main() {
  test('the_documented_example_opens_a_folder', () {
    final guide = File('../../../docs/general-links.md').readAsStringSync();
    final examples = RegExp(
      r'^dev\.stube\.general:/open\?url=\S+$',
      multiLine: true,
    ).allMatches(guide).map((m) => m.group(0)!).toList();
    expect(examples, hasLength(1), reason: 'one example in the guide');

    final web = PrivateLink.webUrl(examples.single);
    expect(web, startsWith('https://home.example.org/app/files/folder/'));
    final (parsed, refused) = FilesLink.parse(
      web!,
      Uri.parse('https://home.example.org'),
    );
    expect(refused, isNull);
    expect(parsed!.kind, 'folder');
  });
}
