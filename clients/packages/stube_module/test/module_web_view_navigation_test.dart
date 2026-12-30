import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/webview_handoff.dart';
import 'package:stube_module/webview_navigation.dart';
import 'package:webview_flutter/webview_flutter.dart';

import 'support/fake_webview_platform.dart';

void main() {
  final origin = Uri.parse('https://home.example.test');

  late FakeWebViewPlatform platform;
  late WebViewController controller;
  late FakeController fake;
  late List<Uri> opened;
  late int unauthenticated;
  late ModuleWebViewNavigation navigation;

  Future<ModuleWebViewNavigation> install({
    Future<void> Function(Uri)? open,
    Future<void> Function()? onUnauthenticated,
  }) async {
    navigation = ModuleWebViewNavigation(
      origin: origin,
      controller: controller,
      openExternal:
          open ??
          (uri) async {
            opened.add(uri);
          },
      onUnauthenticated:
          onUnauthenticated ??
          () async {
            unauthenticated++;
          },
    );
    await navigation.install();
    return navigation;
  }

  Future<NavigationDecision> go(String url, {bool main = true}) async =>
      await fake.delegate.navigate(url, main: main);

  void httpError(String url, int status) => fake.delegate.onHttpError!(
    HttpResponseError(
      response: WebResourceResponse(uri: Uri.parse(url), statusCode: status),
    ),
  );

  setUp(() {
    platform = FakeWebViewPlatform();
    WebViewPlatform.instance = platform;
    controller = WebViewController();
    fake = platform.controllers.single;
    opened = [];
    unauthenticated = 0;
  });

  test('same_origin_navigation_stays_in_webview', () async {
    await install();

    expect(
      await go('https://home.example.test/app/files/folder/1'),
      NavigationDecision.navigate,
    );
    expect(opened, isEmpty);
  });

  test('external_origin_opens_platform_browser', () async {
    await install();

    expect(await go('https://example.com/help'), NavigationDecision.prevent);
    expect(opened, [Uri.parse('https://example.com/help')]);
  });

  test('oauth_navigation_cancelled_and_sign_in_started', () async {
    await install();

    expect(
      await go('https://home.example.test/oauth/authorize?client_id=x'),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://home.example.test/bff/login'),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://home.example.test/login'),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://home.example.test/account/security'),
      NavigationDecision.prevent,
    );
    expect(opened.map((u) => u.path), [
      '/oauth/authorize',
      '/bff/login',
      '/login',
      '/account/security',
    ]);
    expect(opened.first.queryParameters, {'client_id': 'x'});
  });

  test('subframe_external_navigation_is_refused_without_the_browser', () async {
    await install();

    expect(
      await go('https://example.com/ad', main: false),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://home.example.test/login', main: false),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://home.example.test/app/files/preview', main: false),
      NavigationDecision.navigate,
    );
    expect(opened, isEmpty);
  });

  test('a_script_a_frame_or_a_redirect_starts_no_call_or_mail', () async {
    await install();

    for (final url in ['tel:+4912345', 'mailto:ada@example.test']) {
      for (final main in [true, false]) {
        expect(await go(url, main: main), NavigationDecision.prevent);
      }
    }
    expect(opened, isEmpty);
  });

  test('unsupported_schemes_are_refused_not_launched', () async {
    await install();

    for (final url in [
      'javascript:alert(1)',
      'intent://x#Intent;end',
      'file:///etc/passwd',
      'sms:+4912345',
      'whatever:x',
      'data:text/html,hi',
    ]) {
      expect(await go(url), NavigationDecision.prevent, reason: url);
    }
    expect(opened, isEmpty);
  });

  test('handoff_url_and_code_never_reach_the_browser', () async {
    await install();

    expect(
      await go(
        'https://home.example.test/bff/handoff?return_to=%2Fbff%2Fhandoff%2Fdone',
      ),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://home.example.test/bff/handoff/done'),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://other.example.test/bff/handoff?code=unused'),
      NavigationDecision.prevent,
    );
    expect(
      await go('https://other.example.test/bff/%48andoff/done'),
      NavigationDecision.prevent,
    );
    expect(opened, isEmpty);
    // The opener takes a bare Uri: it has no way to carry a request header.
    expect(fake.requests, isEmpty);
  });

  test('blank_page_after_session_end_is_allowed', () async {
    await install();

    expect(await go('about:blank'), NavigationDecision.navigate);
  });

  test('failing_browser_launch_still_cancels_the_navigation', () async {
    await install(open: (_) async => throw StateError('no browser'));

    expect(await go('https://example.com/help'), NavigationDecision.prevent);
    await pumpEventQueue();
  });

  test('slow_browser_launch_does_not_hold_the_navigation', () async {
    final launch = Completer<void>();
    await install(open: (_) => launch.future);

    expect(await go('https://example.com/help'), NavigationDecision.prevent);
    launch.complete();
  });

  test('revoked_session_401_reports_unauthenticated_once', () async {
    await install();

    httpError('https://home.example.test/api/v1/files', 401);
    httpError('https://home.example.test/api/v1/files', 401);
    await pumpEventQueue();

    expect(unauthenticated, 1);
  });

  test('replaced_delegate_cannot_launch_or_end_the_new_session', () async {
    await install();
    final old = fake.delegate;
    await navigation.install();
    old.onHttpError!(
      HttpResponseError(
        response: WebResourceResponse(uri: origin, statusCode: 401),
      ),
    );
    expect(
      await old.navigate('https://example.com/help'),
      NavigationDecision.prevent,
    );
    expect(opened, isEmpty);
    expect(unauthenticated, 0);
    httpError('https://home.example.test/api/v1/files', 401);
    expect(unauthenticated, 1);
  });

  test('cross_origin_401_does_not_end_the_session', () async {
    await install();

    httpError('https://example.com/api', 401);
    httpError('https://home.example.test.evil.test/x', 401);
    fake.delegate.onHttpError!(const HttpResponseError());
    await pumpEventQueue();

    expect(unauthenticated, 0);
  });

  test('other_same_origin_errors_do_not_end_the_session', () async {
    await install();

    for (final status in [400, 403, 404, 429, 500, 503]) {
      httpError('https://home.example.test/api/v1/files', status);
    }
    await pumpEventQueue();

    expect(unauthenticated, 0);
  });

  test('unauthenticated_handler_failure_is_contained', () async {
    await install(onUnauthenticated: () async => throw StateError('boom'));

    httpError('https://home.example.test/api/v1/files', 401);
    await pumpEventQueue();
  });

  test('install_again_reports_the_next_revocation', () async {
    await install();
    httpError('https://home.example.test/api/v1/files', 401);
    await pumpEventQueue();

    await navigation.install();
    httpError('https://home.example.test/api/v1/files', 401);
    await pumpEventQueue();

    expect(unauthenticated, 2);
  });

  test('disposed_navigation_refuses_everything_and_reports_nothing', () async {
    await install();
    navigation.dispose();

    expect(
      await go('https://home.example.test/app/files'),
      NavigationDecision.prevent,
    );
    expect(await go('https://example.com/help'), NavigationDecision.prevent);
    httpError('https://home.example.test/api/v1/files', 401);
    await pumpEventQueue();

    expect(opened, isEmpty);
    expect(unauthenticated, 0);
  });

  test('an_ended_navigation_lets_only_the_blank_page_through_once', () async {
    await install();
    navigation.dispose();

    for (final url in [
      'https://home.example.test/',
      'https://home.example.test/app/files',
      'https://example.com/',
      'about:srcdoc',
      'about:blank#x',
      'about:blank?x',
      'data:text/html,x',
      '',
    ]) {
      expect(await go(url), NavigationDecision.prevent, reason: url);
    }
    expect(await go('about:blank', main: false), NavigationDecision.prevent);
    expect(await go('about:blank'), NavigationDecision.navigate);

    // A load that began before the end finishes late: the blank page still waits.
    fake.delegate.onPageFinished!('https://home.example.test/');
    expect(await go('about:blank'), NavigationDecision.navigate);

    fake.delegate.onPageFinished!('about:blank');
    expect(await go('about:blank'), NavigationDecision.prevent);
    expect(opened, isEmpty);
  });

  test('install_after_dispose_installs_nothing', () async {
    final disposed = ModuleWebViewNavigation(
      origin: origin,
      controller: controller,
      openExternal: (_) async {},
      onUnauthenticated: () async {},
    )..dispose();

    await disposed.install();

    expect(() => fake.delegate, throwsA(isA<Error>()));
  });

  test('installs_only_navigation_callbacks_no_script_or_channel', () async {
    await install();

    // The fake throws on any script run or JavaScript channel; reaching here
    // with no request or html recorded shows the install did neither.
    expect(fake.requests, isEmpty);
    expect(fake.html, isEmpty);
  });

  group('mounted after the handoff', () {
    const doneUrl = 'https://home.example.test/bff/handoff/done';
    late _Cookies cookies;
    late ModuleWebViewHandoff handoff;
    var codes = 0;

    Future<void> mount() async {
      await handoff.start();
      expect(handoff.state, ModuleWebViewHandoffState.ready);
      await install(onUnauthenticated: handoff.reportUnauthenticated);
    }

    setUp(() {
      cookies = _Cookies();
      codes = 0;
      handoff = ModuleWebViewHandoff(
        origin: origin,
        codes: _Codes(() => 'code-${codes++}'),
        controller: controller,
        cookies: cookies,
      );
      fake.onLoad = (request) async {
        await fake.delegate.navigate(request.uri.toString());
        await fake.delegate.navigate(doneUrl);
        fake.delegate.onPageFinished!(doneUrl);
      };
    });

    tearDown(() => handoff.dispose());

    test(
      'revoked_session_401_ends_webview_session_and_asks_to_sign_in',
      () async {
        await mount();
        expect(
          await go('https://home.example.test/app/files'),
          NavigationDecision.navigate,
        );

        httpError('https://home.example.test/api/v1/files', 401);
        await pumpEventQueue();

        expect(handoff.state, ModuleWebViewHandoffState.signInRequired);
        expect(cookies.clears, 1);
        expect(fake.html, [ModuleWebViewHandoff.blankPage]);
      },
    );

    test('signing_in_again_hands_navigation_back_to_the_handoff', () async {
      await mount();
      httpError('https://home.example.test/api/v1/files', 401);
      await pumpEventQueue();

      await handoff.start();
      expect(
        await go('https://home.example.test/app/files'),
        NavigationDecision.prevent,
      );
      await navigation.install();
      expect(
        await go('https://home.example.test/app/files'),
        NavigationDecision.navigate,
      );
      expect(codes, 2);
    });
  });
}

class _Codes implements HandoffCodeSource {
  _Codes(this._next);
  final String Function() _next;

  @override
  Future<HandoffCode> issue() async => HandoffCode(_next());
}

class _Cookies implements WebviewCookieStore {
  var clears = 0;

  @override
  Future<void> clear() async => clears++;
}
