import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/webview_navigation.dart';

void main() {
  final policy = ModuleNavigationPolicy(
    origin: Uri.parse('https://home.example.test'),
  );

  ModuleNavigationVerdict main(String url) =>
      policy.decide(url, isMainFrame: true);
  ModuleNavigationVerdict frame(String url) =>
      policy.decide(url, isMainFrame: false);

  test('same_origin_module_navigation_stays_in_webview', () {
    for (final url in [
      'https://home.example.test/app/files',
      'https://home.example.test/app/files/folder/x?y=1#z',
      'https://HOME.example.test:443/app/photos',
      'https://home.example.test/accounting',
      'https://home.example.test/app/files/login',
    ]) {
      expect(main(url), ModuleNavigationVerdict.allow, reason: url);
      expect(frame(url), ModuleNavigationVerdict.allow, reason: url);
    }
  });

  test('external_origin_opens_platform_browser', () {
    for (final url in [
      'https://example.com/help',
      'http://home.example.test/app/files',
      'https://home.example.test:8443/app/files',
      'https://sub.home.example.test/app/files',
      'https://home.example.test.evil.test/app/files',
      'https://home.example.test./app/files',
    ]) {
      expect(main(url), ModuleNavigationVerdict.openInBrowser, reason: url);
    }
  });

  test('a_call_or_mail_reaches_one_person_and_never_by_navigation', () {
    for (final url in [
      'tel:+12025550100',
      'tel:%2B12025550100',
      'TEL:030555%23',
      'mailto:ada@example.test',
      'mailto:ada%2Bhome@example.test',
    ]) {
      expect(ModuleNavigationPolicy.reachesOnePerson(url), isTrue, reason: url);
      expect(main(url), ModuleNavigationVerdict.refuse, reason: url);
      expect(frame(url), ModuleNavigationVerdict.refuse, reason: url);
    }
  });

  test('a_mail_link_carries_only_an_address', () {
    for (final url in [
      'mailto:ada@example.test?bcc=eve@example.test',
      'mailto:?to=eve@example.test',
      'mailto:ada@example.test#x',
      'mailto:',
      'tel:',
      'tel:+1?x=1',
      'tel:+1;phone-context=example.test',
      'tel://+12025550100',
      'mailto://ada@example.test',
      'sms:+12025550100',
      'intent://call#Intent;scheme=tel;end',
      'javascript:alert(1)',
      'https://example.test',
    ]) {
      expect(
        ModuleNavigationPolicy.reachesOnePerson(url),
        isFalse,
        reason: url,
      );
      if (url.startsWith('https')) continue;
      expect(main(url), ModuleNavigationVerdict.refuse, reason: url);
    }
  });

  test('sign_in_and_account_pages_open_in_platform_browser', () {
    for (final path in [
      '/login',
      '/login/',
      '/login/reset',
      '/oauth/authorize?client_id=x',
      '/oauth/token',
      '/account/',
      '/account/security',
      '/account',
      '/bff/login',
      '/bff/login?return_to=%2Fapp%2Ffiles',
    ]) {
      expect(
        main('https://home.example.test$path'),
        ModuleNavigationVerdict.openInBrowser,
        reason: path,
      );
    }
  });

  test('path_tricks_cannot_hide_sign_in_pages', () {
    for (final path in [
      '/LOGIN',
      '/OAuth/authorize',
      '/app/../login',
      '/app/%2e%2e/oauth/authorize',
      '/%6Cogin',
      '/./account/x',
      '//oauth/authorize',
      '/app/files/..%2F..%2Flogin',
      '/bff/Login',
      '/bff//login',
    ]) {
      expect(
        main('https://home.example.test$path'),
        ModuleNavigationVerdict.openInBrowser,
        reason: path,
      );
    }
  });

  test('handoff_urls_are_never_opened_externally', () {
    for (final path in [
      '/bff/handoff?return_to=%2Fbff%2Fhandoff%2Fdone',
      '/bff/handoff',
      '/bff/handoff/done',
      '/bff/%48andoff',
      '/app/../bff/handoff',
    ]) {
      expect(
        main('https://home.example.test$path'),
        ModuleNavigationVerdict.refuse,
        reason: path,
      );
      expect(
        frame('https://home.example.test$path'),
        ModuleNavigationVerdict.refuse,
        reason: path,
      );
    }
  });

  test('subframe_navigation_never_opens_the_browser', () {
    expect(frame('https://example.com/ad'), ModuleNavigationVerdict.refuse);
    expect(
      frame('https://home.example.test/login'),
      ModuleNavigationVerdict.refuse,
    );
    expect(
      frame('https://home.example.test/oauth/authorize'),
      ModuleNavigationVerdict.refuse,
    );
    expect(frame('about:blank'), ModuleNavigationVerdict.allow);
    expect(frame('about:srcdoc'), ModuleNavigationVerdict.allow);
  });

  test('unsupported_schemes_are_refused', () {
    for (final url in [
      'javascript:alert(1)',
      'JavaScript:alert(1)',
      'data:text/html,<script>1</script>',
      'blob:https://home.example.test/6f1c',
      'file:///etc/passwd',
      'content://media/external/images/1',
      'intent://scan#Intent;scheme=zxing;end',
      'sms:+4912345',
      'ftp://home.example.test/x',
      'ws://home.example.test/x',
      'wss://home.example.test/x',
      'stube://handoff?code=x',
      '',
      'not a url',
      '/app/files',
      '//example.com/x',
    ]) {
      expect(main(url), ModuleNavigationVerdict.refuse, reason: url);
      expect(frame(url), ModuleNavigationVerdict.refuse, reason: url);
    }
    expect(main('about:blank'), ModuleNavigationVerdict.allow);
    expect(main('about:srcdoc'), ModuleNavigationVerdict.refuse);
  });

  test('credentialed_urls_are_refused', () {
    for (final url in [
      'https://user:secret@example.com/x',
      'https://user@home.example.test/app/files',
      'https://home.example.test@example.com/x',
    ]) {
      expect(main(url), ModuleNavigationVerdict.refuse, reason: url);
    }
  });

  test('default_ports_do_not_split_the_origin', () {
    final dev = ModuleNavigationPolicy(
      origin: Uri.parse('http://nas.local:80'),
    );
    expect(
      dev.decide('http://nas.local/app/files', isMainFrame: true),
      ModuleNavigationVerdict.allow,
    );
    expect(
      dev.decide('https://nas.local/app/files', isMainFrame: true),
      ModuleNavigationVerdict.openInBrowser,
    );
  });
}
