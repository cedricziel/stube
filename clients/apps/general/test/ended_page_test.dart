import 'package:fake_async/fake_async.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/modules/ended_page.dart';
import 'package:stube_module/module_web_view.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/webview_platform.dart';

void main() {
  late HostController web;
  late EndedPage page;

  setUp(() {
    final platform = HostWebViewPlatform();
    WebViewPlatform.instance = platform;
    page = EndedPage(WebViewController());
    web = platform.page;
  });

  test('only_the_blank_page_may_load_and_only_until_it_has', () {
    fakeAsync((async) {
      web.staysOpen = true;
      bool? gone;
      page.end().then((answer) => gone = answer);
      async.elapse(const Duration(milliseconds: 50));

      for (final url in [
        'https://home.example.org/',
        'https://example.com/',
        'about:srcdoc',
        'about:blank#x',
        'data:text/html,x',
        '',
      ]) {
        expect(
          web.delegate.navigate(url),
          NavigationDecision.prevent,
          reason: url,
        );
      }
      expect(
        web.delegate.navigate('about:blank', main: false),
        NavigationDecision.prevent,
      );
      expect(web.delegate.navigate('about:blank'), NavigationDecision.navigate);

      // The old page finishing late is not the blank one.
      web.delegate.onPageFinished!('https://home.example.org/');
      async.flushMicrotasks();
      expect(gone, isNull);

      web.delegate.onPageFinished!('about:blank');
      async.flushMicrotasks();
      expect(gone, isTrue);
      expect(web.delegate.navigate('about:blank'), NavigationDecision.prevent);
      expect(async.pendingTimers, isEmpty);
    });
  });

  test('a_later_call_gets_the_full_time', () {
    fakeAsync((async) {
      web.staysOpen = true;
      final answers = <String>[];
      page.end().then((gone) => answers.add('first $gone'));
      async.elapse(const Duration(milliseconds: 4900));
      page.end().then((gone) => answers.add('second $gone'));
      async.elapse(const Duration(seconds: 2));
      expect(answers, isEmpty);

      web.staysOpen = false;
      async.elapse(const Duration(seconds: 2));
      expect(answers, ['first true', 'second true']);
      expect(async.pendingTimers, isEmpty);
    });
  });

  test('the_blank_page_is_asked_for_again_until_the_time_is_up', () {
    fakeAsync((async) {
      web.staysOpen = true;
      final answers = <bool>[];
      page.end().then(answers.add);
      async.elapse(const Duration(milliseconds: 4900));
      expect(answers, isEmpty);
      expect(web.html.length, inInclusiveRange(4, 9));
      expect(web.html.toSet(), {ModuleWebViewHandoff.blankPage});
      expect(web.scripts, hasLength(web.html.length));

      async.elapse(const Duration(milliseconds: 100));
      expect(answers, [false]);
      expect(async.pendingTimers, isEmpty);

      web.staysOpen = false;
      page.end().then(answers.add);
      async.flushMicrotasks();
      expect(answers, [false, true]);

      final asked = web.html.length;
      page.end().then(answers.add);
      async.flushMicrotasks();
      expect(answers, [false, true, true]);
      expect(web.html, hasLength(asked), reason: 'it is gone already');
    });
  });
}
