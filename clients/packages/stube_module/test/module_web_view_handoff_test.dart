import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/webview_handoff.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

import 'support/fake_webview_platform.dart';

void main() {
  final origin = Uri.parse('https://home.example.test');
  const handoffUrl =
      'https://home.example.test/bff/handoff?return_to=%2Fbff%2Fhandoff%2Fdone';
  const doneUrl = 'https://home.example.test/bff/handoff/done';

  late FakeWebViewPlatform platform;
  late _Codes codes;
  late _Cookies cookies;
  late WebViewController controller;
  late FakeController fake;
  late Set<String> spent;
  late ModuleWebViewHandoff handoff;

  ModuleWebViewHandoff make({
    int maxAttempts = 3,
    Duration timeout = const Duration(seconds: 5),
  }) => handoff = ModuleWebViewHandoff(
    origin: origin,
    codes: codes,
    controller: controller,
    cookies: cookies,
    maxAttempts: maxAttempts,
    attemptTimeout: timeout,
  );

  /// A server that redeems each code once: the first load of a code lands on
  /// the done page, a repeat lands on the expired page.
  Future<void> serve(LoadRequestParams request) async {
    final code = request.headers[handoffCodeHeader];
    final delegate = fake.delegate;
    await delegate.navigate(request.uri.toString());
    if (code != null && request.uri.queryParameters['code'] == null) {
      if (spent.add(code)) {
        await delegate.navigate(doneUrl);
        delegate.onPageFinished!(doneUrl);
        return;
      }
    }
    delegate.onPageFinished!(request.uri.toString());
  }

  setUp(() {
    platform = FakeWebViewPlatform();
    WebViewPlatform.instance = platform;
    controller = WebViewController();
    fake = platform.controllers.single;
    fake.onLoad = serve;
    codes = _Codes();
    cookies = _Cookies();
    spent = {};
  });

  test('handoff_sets_cookie_without_exposing_tokens', () async {
    await make().start();

    expect(handoff.state, ModuleWebViewHandoffState.ready);
    // The cookie is the server's `Set-Cookie` into the webview's own store;
    // the only credential the app hands the page is the one-time code.
    expect(fake.requests, hasLength(1));
    expect(fake.requests.single.headers.keys, [handoffCodeHeader]);
    expect(fake.requests.single.method, LoadRequestMethod.get);
    expect(fake.requests.single.body, isNull);
    expect(cookies.clears, 0);
    // No script ran and no JavaScript channel exists (the fake throws on both).
    expect(fake.html, isEmpty);
  });

  test('handoff_sends_code_in_header_never_in_url', () async {
    await make().start();

    final request = fake.requests.single;
    expect(request.uri.toString(), handoffUrl);
    expect(request.uri.queryParameters.keys, ['return_to']);
    expect(request.uri.toString(), isNot(contains(codes.issued.single)));
    expect(request.headers[handoffCodeHeader], codes.issued.single);
    expect(request.uri.origin, origin.origin);
  });

  test('reused_code_requests_new_code', () async {
    spent.add(codes.nextValue);

    await make().start();

    expect(codes.issued, hasLength(2));
    expect(fake.requests.map((r) => r.headers[handoffCodeHeader]), [
      codes.issued[0],
      codes.issued[1],
    ]);
    expect(codes.issued[0], isNot(codes.issued[1]));
    expect(handoff.state, ModuleWebViewHandoffState.ready);
  });

  test('retries_stop_at_the_attempt_bound', () async {
    fake.onLoad = (request) async =>
        fake.delegate.onPageFinished!(request.uri.toString());

    await make(maxAttempts: 3).start();

    expect(codes.issued, hasLength(3));
    expect(fake.requests, hasLength(3));
    expect(handoff.state, ModuleWebViewHandoffState.unavailable);
  });

  test('a_failed_native_load_gets_a_new_code', () async {
    var first = true;
    fake.onLoad = (request) async {
      if (first) {
        first = false;
        throw StateError('platform said no');
      }
      await serve(request);
    };

    await make().start();

    expect(codes.issued, hasLength(2));
    expect(handoff.state, ModuleWebViewHandoffState.ready);
  });

  testWidgets('stalled_platform_load_cannot_block_or_fail_the_next_attempt', (
    tester,
  ) async {
    final stalled = Completer<void>();
    fake.onLoad = (_) async {
      if (fake.requests.length == 1) await stalled.future;
    };
    final starting = make(maxAttempts: 2).start();
    await tester.pump();
    expect(fake.requests, hasLength(1));

    await tester.pump(const Duration(seconds: 5));
    expect(fake.requests, hasLength(2));
    expect(codes.issued.toSet(), hasLength(2));

    stalled.completeError(StateError('first request failed late'));
    await tester.pump();
    expect(handoff.state, ModuleWebViewHandoffState.establishing);
    fake.delegate.onPageFinished!(doneUrl);
    await tester.pump();
    await starting;
    expect(handoff.state, ModuleWebViewHandoffState.ready);
  });

  test('a_silent_page_times_out_and_retries_with_a_new_code', () async {
    var requests = 0;
    fake.onLoad = (request) async {
      if (++requests == 1) return;
      await serve(request);
    };

    await make(timeout: const Duration(milliseconds: 20)).start();

    expect(codes.issued, hasLength(2));
    expect(handoff.state, ModuleWebViewHandoffState.ready);
  });

  test('main_frame_http_error_gets_a_new_code', () async {
    var first = true;
    fake.onLoad = (request) async {
      if (first) {
        first = false;
        fake.delegate.onHttpError!(const HttpResponseError());
        return;
      }
      await serve(request);
    };

    await make().start();

    expect(codes.issued, hasLength(2));
  });

  test('unauthenticated_code_request_asks_to_sign_in_again', () async {
    codes.failWith = HandoffIssueFailure.signInAgain;

    await make().start();

    expect(handoff.state, ModuleWebViewHandoffState.signInRequired);
    expect(fake.requests, isEmpty);
  });

  test('forbidden_code_request_loads_nothing', () async {
    codes.failWith = HandoffIssueFailure.forbidden;

    await make().start();

    expect(handoff.state, ModuleWebViewHandoffState.forbidden);
    expect(fake.requests, isEmpty);
  });

  test('rate_limited_code_request_is_not_retried', () async {
    codes.failWith = HandoffIssueFailure.rateLimited;

    await make().start();

    expect(codes.calls, 1);
    expect(handoff.state, ModuleWebViewHandoffState.unavailable);
  });

  test('unavailable_code_request_is_retried_up_to_the_bound', () async {
    codes.failWith = HandoffIssueFailure.unavailable;

    await make(maxAttempts: 2).start();

    expect(codes.calls, 2);
    expect(fake.requests, isEmpty);
    expect(handoff.state, ModuleWebViewHandoffState.unavailable);
  });

  test('redirect_to_another_origin_is_refused_and_not_retried', () async {
    final decision = Completer<NavigationDecision>();
    fake.onLoad = (request) async {
      await fake.delegate.navigate(request.uri.toString());
      decision.complete(fake.delegate.navigate('https://evil.example/steal'));
    };

    await make().start();

    expect(await decision.future, NavigationDecision.prevent);
    expect(codes.issued, hasLength(1));
    expect(handoff.state, ModuleWebViewHandoffState.unavailable);
  });

  test('only_the_handoff_and_its_done_page_may_load', () async {
    fake.onLoad = null;
    final loading = make().start();
    await pumpEventQueue();
    // Pending: the handoff and done page pass, nothing else does.
    expect(
      await fake.delegate.navigate(handoffUrl),
      NavigationDecision.navigate,
    );
    expect(await fake.delegate.navigate(doneUrl), NavigationDecision.navigate);
    for (final other in [
      'https://home.example.test/app/files',
      'https://home.example.test/bff/handoff?return_to=%2Fapp&code=x',
      'https://home.example.test/bff/handoff',
      'http://home.example.test/bff/handoff/done',
      'https://home.example.test:8443/bff/handoff/done',
      'https://home.example.test.evil.example/bff/handoff/done',
    ]) {
      expect(
        await fake.delegate.navigate(other),
        NavigationDecision.prevent,
        reason: other,
      );
    }
    fake.delegate.onPageFinished!(doneUrl);
    await loading;
  });

  test('restart_reclaims_navigation_from_the_host', () async {
    await make().start();
    await controller.setNavigationDelegate(
      NavigationDelegate(
        onNavigationRequest: (_) => NavigationDecision.navigate,
      ),
    );
    final host = fake.delegate;
    fake.onLoad = null;
    final restart = handoff.start();
    await pumpEventQueue();
    expect(fake.delegate, isNot(same(host)));
    fake.delegate.onPageFinished!(doneUrl);
    await restart;
    expect(handoff.state, ModuleWebViewHandoffState.ready);
  });

  test('old_delegate_cannot_complete_a_new_attempt', () async {
    fake.onLoad = null;
    final first = make().start();
    await pumpEventQueue();
    final old = fake.delegate;
    old.onHttpError!(const HttpResponseError());
    await pumpEventQueue();
    expect(fake.requests, hasLength(2));
    old.onPageFinished!(doneUrl);
    await pumpEventQueue();
    expect(handoff.state, ModuleWebViewHandoffState.establishing);
    fake.delegate.onPageFinished!(doneUrl);
    await first;
    expect(handoff.state, ModuleWebViewHandoffState.ready);
  });

  test('navigation_after_ready_is_refused_until_the_host_takes_over', () async {
    await make().start();

    expect(
      await fake.delegate.navigate('https://home.example.test/app/files'),
      NavigationDecision.prevent,
    );
    expect(
      await fake.delegate.navigate('about:blank'),
      NavigationDecision.navigate,
    );
  });

  test('revoked_app_family_ends_webview_session', () async {
    await make().start();

    await handoff.reportUnauthenticated();

    expect(handoff.state, ModuleWebViewHandoffState.signInRequired);
    expect(cookies.clears, 1);
    expect(fake.html, [ModuleWebViewHandoff.blankPage]);
  });

  test('end_clears_cookies_and_blanks_the_page', () async {
    await make().start();

    await handoff.end();

    expect(handoff.state, ModuleWebViewHandoffState.ended);
    expect(cookies.clears, 1);
    expect(fake.html, [ModuleWebViewHandoff.blankPage]);
  });

  test('failing_cookie_clear_still_blanks_the_page', () async {
    await make().start();
    cookies.failWith = StateError('store busy');

    await expectLater(handoff.end(), throwsStateError);

    expect(fake.html, [ModuleWebViewHandoff.blankPage]);
  });

  test('code_reply_after_end_is_dropped_unloaded', () async {
    final gate = Completer<void>();
    codes.gate = gate;
    final starting = make().start();
    await pumpEventQueue();

    await handoff.end();
    gate.complete();
    await starting;

    expect(codes.issued, hasLength(1));
    expect(fake.requests, isEmpty);
    expect(handoff.state, ModuleWebViewHandoffState.ended);
  });

  test('older_start_cannot_load_its_code_after_a_newer_one', () async {
    final gate = Completer<void>();
    codes.gate = gate;
    make();
    final older = handoff.start();
    await pumpEventQueue();
    codes.gate = null;

    await handoff.start();
    gate.complete();
    await older;

    expect(fake.requests, hasLength(1));
    expect(fake.requests.single.headers[handoffCodeHeader], codes.issued[1]);
    expect(handoff.state, ModuleWebViewHandoffState.ready);
  });

  test('page_event_after_end_changes_nothing', () async {
    fake.onLoad = null;
    final starting = make().start();
    await pumpEventQueue();
    await handoff.end();
    await starting;

    fake.delegate.onPageFinished!(doneUrl);

    expect(handoff.state, ModuleWebViewHandoffState.ended);
  });

  test('disposed_handoff_ignores_late_events', () async {
    fake.onLoad = null;
    final starting = make().start();
    await pumpEventQueue();
    handoff.dispose();

    fake.delegate.onPageFinished!(doneUrl);
    await starting;

    expect(handoff.state, ModuleWebViewHandoffState.establishing);
  });

  test('code_and_token_stay_out_of_logs_and_state', () async {
    final printed = <String>[];
    await runZoned(
      () async {
        spent.add(codes.nextValue);
        await make().start();
        await handoff.end();
      },
      zoneSpecification: ZoneSpecification(
        print: (_, _, _, line) => printed.add(line),
      ),
    );

    for (final code in codes.issued) {
      expect(printed.join('\n'), isNot(contains(code)));
      expect(handoff.toString(), isNot(contains(code)));
    }
  });

  test('platform_cookie_store_clears_the_webview_cookie_manager', () async {
    await const PlatformWebviewCookieStore().clear();

    expect(platform.cookieManagers.single.clears, 1);
  });
}

class _Codes implements HandoffCodeSource {
  final issued = <String>[];
  var calls = 0;
  HandoffIssueFailure? failWith;
  Completer<void>? gate;

  /// The value the next [issue] hands out.
  String get nextValue => 'code-${issued.length}';

  @override
  Future<HandoffCode> issue() async {
    calls++;
    final failure = failWith;
    if (failure != null) throw HandoffIssueException(failure);
    final value = nextValue;
    issued.add(value);
    await gate?.future;
    return HandoffCode(value);
  }
}

class _Cookies implements WebviewCookieStore {
  var clears = 0;
  Object? failWith;

  @override
  Future<void> clear() async {
    clears++;
    if (failWith != null) throw failWith!;
  }
}
