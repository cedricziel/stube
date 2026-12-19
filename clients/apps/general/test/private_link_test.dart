import 'package:flutter_test/flutter_test.dart';
import 'package:general/files_link.dart';
import 'package:general/private_link.dart';

/// The private-use link's own shape (mobile-apps task 26.1b). Whether the web URL inside it names
/// a Files object of the signed-in server is `FilesLink`'s decision, proven in files_link_test.dart.
void main() {
  const id = 'stube:files:folder:0190aa00-0000-7000-8000-000000000001';
  const web = 'https://home.example.org/app/files/folder/$id';
  final encoded = Uri.encodeComponent(web);
  final origin = Uri.parse('https://home.example.org');

  test('the_example_link_opens_a_folder', () {
    final web = PrivateLink.webUrl('dev.stube.general:/open?url=$encoded');

    expect(web, 'https://home.example.org/app/files/folder/$id');
    final (parsed, refused) = FilesLink.parse(web!, origin);
    expect(refused, isNull);
    expect(parsed!.route, '/files/folder/$id');
  });

  test('the_scheme_is_not_case_sensitive_the_rest_is_exact', () {
    expect(PrivateLink.webUrl('DEV.Stube.General:/open?url=$encoded'), web);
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
          'https://stube.58lab.org/oauth/app-callback/general?code=c&state=s',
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
        final link =
            'dev.stube.general:/open?url=${Uri.encodeComponent(carried)}';
        final text = PrivateLink.webUrl(link);
        expect(text, carried);
        final (opened, refused) = FilesLink.parse(text!, origin);
        expect(opened, isNull, reason: carried);
        expect(refused, isNotNull, reason: carried);
      }
    },
  );

  test('the_refusal_never_repeats_the_link', () {
    expect(privateLinkRefusedMessage, isNot(contains('dev.stube')));
    expect(privateLinkRefusedMessage, isNot(contains('http')));
  });

  test('a_link_nobody_pasted_is_not_told_to_paste', () {
    for (final refusal in FilesLinkRefusal.values) {
      expect(
        filesLinkMessage(
          refusal,
          host: 'home.example.org',
          household: 'Flat',
          pasted: false,
        ),
        isNot(contains('Paste')),
        reason: '$refusal',
      );
    }
  });
}
