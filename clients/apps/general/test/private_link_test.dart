import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_link.dart';
import 'package:general/private_link.dart';
import 'package:general/shared_link.dart';
import 'package:general/texts/de.dart';
import 'package:general/texts/en.dart';

/// The private-use link's own shape (mobile-apps task 26.1d). Whether the web URL inside it names
/// a Files object of the signed-in server is `FilesLink`'s decision, proven in files_link_test.dart.
void main() {
  const id = 'stube:files:folder:0190aa00-0000-7000-8000-000000000001';
  const web = 'https://home.example.org/app/files/folder/$id';
  final encoded = encodeAll(web);
  final origin = Uri.parse('https://home.example.org');

  test('the_example_link_opens_a_folder', () {
    final web = PrivateLink.webUrl('dev.stube.general:/open?url=$encoded');

    expect(web, 'https://home.example.org/app/files/folder/$id');
    final (parsed, refused) = FilesLink.parse(web!, origin);
    expect(refused, isNull);
    expect(parsed!.route, '/files/folder/$id');
  });

  test('one_url_parameter_is_the_whole_link', () {
    expect(PrivateLink.webUrl('dev.stube.general:/open?url=$encoded'), web);
    for (final other in [
      'dev.stube.general:/open?url=$encoded&url=$encoded',
      'dev.stube.general:/open?url=$encoded&next=https%3A%2F%2Fevil.example',
      'dev.stube.general:/open?next=$encoded',
      'dev.stube.general:/open?URL=$encoded',
      'dev.stube.general:/open?url=',
      'dev.stube.general:/open?url',
      'dev.stube.general:/open',
      'dev.stube.general:/open?',
    ]) {
      expect(PrivateLink.webUrl(other), isNull, reason: 'a link with $other');
    }
  });

  group('a link that is not exactly that form is refused', () {
    final refused = <String, String>{
      'a_host': 'dev.stube.general://open?url=$encoded',
      'another_host_before_the_path':
          'dev.stube.general://evil.example/open?url=$encoded',
      'user_information': 'dev.stube.general://alex:pw@open/?url=$encoded',
      'another_path': 'dev.stube.general:/close?url=$encoded',
      'a_longer_path': 'dev.stube.general:/open/files?url=$encoded',
      'a_trailing_slash': 'dev.stube.general:/open/?url=$encoded',
      'a_path_without_slash': 'dev.stube.general:open?url=$encoded',
      'a_fragment': 'dev.stube.general:/open?url=$encoded#frag',
      'another_scheme': 'dev.stube.photos:/open?url=$encoded',
      'a_web_scheme': 'https://home.example.org/open?url=$encoded',
      'the_sign_in_callback':
          'dev.stube.general.auth:/oauth/callback?code=c&state=s',
      'a_broken_escape': 'dev.stube.general:/open?url=%zz',
      'whitespace': 'dev.stube.general:/open?url=$encoded ',
      'a_newline': 'dev.stube.general:/open?url=$encoded\n',
      'nothing': '',
      'a_link_longer_than_any_hub_link':
          'dev.stube.general:/open?url=${'a' * PrivateLink.maxLength}',
    };
    for (final MapEntry(:key, :value) in refused.entries) {
      test('refused_$key', () => expect(PrivateLink.webUrl(value), isNull));
    }
  });

  test(
    'a_url_that_is_not_a_web_address_passes_through_to_be_refused_there',
    () {
      // The private link carries a string; FilesLink decides, so the link cannot be a redirect.
      for (final carried in [
        'javascript:alert(1)',
        'file:///etc/passwd',
        '//evil.example/app/files/folder/$id',
        'dev.stube.general:/open?url=$encoded',
        'https://evil.example/app/files/folder/$id',
        'https://alex:pw@home.example.org/app/files/folder/$id',
        'http://home.example.org/app/files/folder/$id',
        '$web?next=https://evil.example',
      ]) {
        final link = 'dev.stube.general:/open?url=${encodeAll(carried)}';
        final text = PrivateLink.webUrl(link);
        expect(text, carried);
        final (opened, refused) = FilesLink.parse(text!, origin);
        expect(opened, isNull, reason: carried);
        expect(refused, isNotNull, reason: carried);
      }
    },
  );

  test('the_system_link_may_spell_the_scheme_in_capitals_the_rest_is_exact', () {
    expect(
      PrivateLink.webUrlFromSystem('DEV.Stube.General:/open?url=$encoded'),
      web,
    );
    expect(
      PrivateLink.webUrlFromSystem('dev.stube.general:/open?url=$encoded'),
      web,
    );
    expect(
      PrivateLink.webUrlFromSystem('DEV.Stube.General:/OPEN?url=$encoded'),
      isNull,
    );
    // Only the scheme is folded; a capital after it is still a different link.
    expect(
      PrivateLink.webUrlFromSystem('DEV.Stube.General:/open?URL=$encoded'),
      isNull,
    );
  });

  group('the strict reading is the same one Android reviews with', () {
    final wrappers = <String, String>{
      'an_encoded_folder_link': 'dev.stube.general:/open?url=$encoded',
      'a_plus_for_a_space': 'dev.stube.general:/open?url=a+b',
      'a_raw_slash': 'dev.stube.general:/open?url=https://home.example.org/',
      'an_unencoded_web_address': 'dev.stube.general:/open?url=$web',
      'a_second_parameter': 'dev.stube.general:/open?url=$encoded&x=1',
      'a_repeated_url': 'dev.stube.general:/open?url=$encoded&url=$encoded',
      'a_fragment': 'dev.stube.general:/open?url=$encoded#f',
      'a_stray_percent': 'dev.stube.general:/open?url=%',
      'malformed_utf8': 'dev.stube.general:/open?url=%ff%fe',
      'an_encoded_space': 'dev.stube.general:/open?url=a%20b',
      'an_encoded_control': 'dev.stube.general:/open?url=a%00b',
      'an_encoded_nel': 'dev.stube.general:/open?url=a%C2%85b',
      'an_authority': 'dev.stube.general://open?url=$encoded',
      'another_path': 'dev.stube.general:/close?url=$encoded',
      'capitals_in_the_scheme': 'DEV.stube.general:/open?url=$encoded',
      'an_empty_value': 'dev.stube.general:/open?url=',
      'over_2048_decoded': 'dev.stube.general:/open?url=${'a' * 2049}',
      'exactly_2048_decoded': 'dev.stube.general:/open?url=${'a' * 2048}',
    };
    for (final MapEntry(:key, :value) in wrappers.entries) {
      test('both_read_${key}_alike', () {
        expect(textToReview(value), PrivateLink.webUrl(value));
      });
    }

    test('a_wrapper_over_2048_decoded_characters_is_refused_not_cut', () {
      expect(
        PrivateLink.webUrl('dev.stube.general:/open?url=${'a' * 2049}'),
        isNull,
      );
      expect(
        PrivateLink.webUrl('dev.stube.general:/open?url=${'a' * 2048}'),
        'a' * 2048,
      );
    });

    test('nothing_longer_than_the_longest_wrapper_is_read', () {
      final longest = 'dev.stube.general:/open?url=${'a' * (2048 * 3)}';
      expect(longest.length, PrivateLink.maxLength);
      expect(PrivateLink.webUrl('${longest}a'), isNull);
    });
  });

  test('the_refusal_never_repeats_the_link', () {
    expect(const EnglishHubTexts().linkNotForHub, isNot(contains('dev.stube')));
    expect(const EnglishHubTexts().linkNotForHub, isNot(contains('http')));
  });

  test('a_link_nobody_pasted_is_not_told_to_paste', () {
    for (final (says, paste) in const [
      (EnglishHubTexts(), 'Paste'),
      (GermanHubTexts(), 'Füge'),
      (FormalGermanHubTexts(), 'Fügen'),
    ]) {
      for (final refusal in FilesLinkRefusal.values) {
        expect(
          says.linkRefused(
            refusal,
            host: 'home.example.org',
            household: 'Flat',
            pasted: false,
          ),
          isNot(contains(paste)),
          reason: '$refusal',
        );
      }
    }
  });
}

/// Percent-encodes everything but the unreserved characters, as a Shortcuts "URL Encode" does for
/// a value that must survive a strict reader; `Uri.encodeComponent` leaves `!*'()` bare.
String encodeAll(String value) => [
  for (final byte in utf8.encode(value))
    if (RegExp(r'[A-Za-z0-9\-._~]').hasMatch(String.fromCharCode(byte)))
      String.fromCharCode(byte)
    else
      '%${byte.toRadixString(16).toUpperCase().padLeft(2, '0')}',
].join();
