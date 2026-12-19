import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_link.dart';
import 'package:general/private_link.dart';
import 'package:general/universal_link.dart';

/// The `/app/…` link iOS hands over for an associated domain (mobile-apps task 26.1c): what is a
/// universal link at all, and where a link that Files did not open goes.
void main() {
  const uuid = '0190aa00-0000-7000-8000-0000000000';
  const folder =
      'https://home.example.org/app/files/folder/stube:files:folder:${uuid}01';

  test('a_files_link_and_other_app_routes_are_universal_links', () {
    for (final link in [
      folder,
      'https://home.example.org/app/photos/photo/abc',
      'https://home.example.org/app',
      'https://home.example.org/app/',
      'HTTPS://Home.Example.org:443/app/files',
      'https://home.example.org/app/files/trash?x=1#top',
    ]) {
      expect(UniversalLink.parse(link), isNotNull, reason: link);
    }
  });

  test('the_link_is_kept_exactly_as_the_system_sent_it', () {
    const link = 'https://home.example.org/app/photos/photo/abc?lang=de#top';
    expect(UniversalLink.parse(link).toString(), link);
  });

  group('refused', () {
    for (final (name, link) in [
      ('a_plain_http_link', 'http://home.example.org/app/files'),
      (
        'a_sign_in_in_the_address',
        'https://me:secret@home.example.org/app/files',
      ),
      ('a_user_name_only', 'https://me@home.example.org/app/files'),
      ('another_port', 'https://home.example.org:8443/app/files'),
      ('no_host', 'https:///app/files'),
      (
        'the_sign_in_callback',
        'https://stube.58lab.org/oauth/app-callback/general?state=s',
      ),
      ('another_path', 'https://home.example.org/files/folder/x'),
      ('a_longer_first_segment', 'https://home.example.org/application/files'),
      ('an_encoded_separator', 'https://home.example.org/app%2Ffiles'),
      ('a_backslash', r'https://home.example.org\@evil.example.net/app/files'),
      ('whitespace', 'https://home.example.org/app/files x'),
      ('a_control_character', 'https://home.example.org/app/files\u0000'),
      ('a_private_link', 'dev.stube.general:/open?url=x'),
      ('empty', ''),
    ]) {
      test(name, () => expect(UniversalLink.parse(link), isNull));
    }

    test('an_over_long_link', () {
      final long =
          'https://home.example.org/app/files/${'a' * UniversalLink.maxLength}';
      expect(UniversalLink.parse(long), isNull);
    });
  });

  test('the_scheme_tells_a_universal_link_from_a_private_one', () {
    expect(UniversalLink.looksLike(folder), isTrue);
    expect(UniversalLink.looksLike('HTTPS://home.example.org/app'), isTrue);
    expect(UniversalLink.looksLike('dev.stube.general:/open?url=x'), isFalse);
    expect(UniversalLink.looksLike('http://home.example.org/app'), isFalse);
    expect(UniversalLink.looksLike(''), isFalse);
    expect(
      PrivateLink.webUrl(folder),
      isNull,
      reason: 'a universal link is never read as a private-use link',
    );
  });

  test('the_sign_in_callback_is_not_a_universal_link', () {
    const callback =
        'https://stube.58lab.org/oauth/app-callback/general?code=c&state=s';
    expect(UniversalLink.parse(callback), isNull);
  });

  test('only_what_hub_does_not_handle_goes_to_the_browser', () {
    final browser = {
      FilesLinkRefusal.otherServer,
      FilesLinkRefusal.notFiles,
      FilesLinkRefusal.notCanonical,
      FilesLinkRefusal.filesUnsupported,
    };
    for (final refusal in FilesLinkRefusal.values) {
      expect(
        fallbackFor(refusal),
        browser.contains(refusal)
            ? UniversalLinkFallback.browser
            : UniversalLinkFallback.notice,
        reason: '$refusal',
      );
    }
  });

  test('a_server_with_a_sign_in_or_a_downgrade_is_never_sent_on', () {
    final origin = Uri.parse('https://home.example.org');
    expect(
      FilesLink.parse('http://home.example.org/app/files/folder/x', origin).$2,
      FilesLinkRefusal.unsafe,
    );
    expect(fallbackFor(FilesLinkRefusal.unsafe), UniversalLinkFallback.notice);
  });
}
