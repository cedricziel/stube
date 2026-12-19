import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_link.dart';
import 'package:general/private_link.dart';
import 'package:general/universal_link.dart';

/// The guide's examples are the links Hub accepts (mobile-apps tasks 26.1d and 26.1f).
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

  test('the_documented_setup_names_the_entitlement_and_the_server_opt_in', () {
    final guide = File('../../../docs/general-links.md').readAsStringSync();
    final entitlements = File('ios/Runner/Runner.entitlements')
        .readAsStringSync();

    expect(guide, contains('applinks:home.example.org'));
    expect(guide, contains(r'$(APP_LINK_DOMAIN)'));
    expect(guide, contains('deep_links = true'));
    expect(
      RegExp(r'applinks:\$\(APP_LINK_DOMAIN\)').allMatches(entitlements),
      hasLength(1),
      reason: 'the sign-in domain entry is the one the guide tells you to keep',
    );
    expect(entitlements, isNot(contains('home.example.org')));
  });

  test('a_documented_universal_link_example_opens_a_folder', () {
    const link =
        'https://home.example.org/app/files/folder/stube:files:folder:0190aa00-0000-7000-8000-000000000001';
    expect(UniversalLink.parse(link), isNotNull);
    expect(
      FilesLink.parse(link, Uri.parse('https://home.example.org')).$1?.kind,
      'folder',
    );
  });
}
