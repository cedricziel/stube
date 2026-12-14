import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/photos_browser_authenticator.dart';
import 'package:stube_core/flutter.dart';
import 'package:stube_core/stube_core.dart';

const _channel = MethodChannel('dev.stube.photos/auth');
const _redirect = 'https://stube.58lab.org/oauth/app-callback/photos';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  final calls = <MethodCall>[];

  tearDown(() {
    messenger.setMockMethodCallHandler(_channel, null);
    calls.clear();
  });

  test(
    'Photos selects its native iOS authenticator and shared plugin elsewhere',
    () {
      expect(
        photosBrowserAuthenticatorForPlatform(isIOS: true),
        isA<PhotosBrowserAuthenticator>(),
      );
      expect(
        photosBrowserAuthenticatorForPlatform(isIOS: false),
        isA<FlutterBrowserAuthenticator>(),
      );
    },
  );

  test('authenticate uses the Photos channel and preserves its HTTPS callback', () async {
    messenger.setMockMethodCallHandler(_channel, (call) async {
      calls.add(call);
      return '$_redirect?code=code-1&state=state-1&iss=https%3A%2F%2Fhome.example.org';
    });
    final request = Uri.https('home.example.org', '/oauth/authorize', {
      'redirect_uri': _redirect,
      'state': 'state-1',
      'code_challenge': 'challenge',
      'code_challenge_method': 'S256',
    });

    final callback = await PhotosBrowserAuthenticator().authenticate(request);

    expect(calls, hasLength(1));
    expect(calls.single.method, 'authenticate');
    final arguments = calls.single.arguments as Map<Object?, Object?>;
    expect(arguments['url'], request.toString());
    expect(arguments['callbackUrlScheme'], 'https');
    expect(arguments['options'], {
      'preferEphemeral': false,
      'httpsHost': 'stube.58lab.org',
      'httpsPath': '/oauth/app-callback/photos',
    });
    expect(callback?.scheme, 'https');
    expect(callback?.host, 'stube.58lab.org');
    expect(callback?.path, '/oauth/app-callback/photos');
  });

  test('native launch errors map only to fixed safe failures', () async {
    messenger.setMockMethodCallHandler(_channel, (call) async {
      throw PlatformException(
        code: 'AUTH_SESSION_START_REJECTED',
        message: 'raw native text',
        details: 'private detail',
      );
    });

    await expectLater(
      PhotosBrowserAuthenticator().authenticate(
        Uri.https('home.example.org', '/authorize', {
          'redirect_uri': _redirect,
          'state': 'state-1',
        }),
      ),
      throwsA(
        isA<BrowserAuthenticationException>().having(
          (error) => error.failure,
          'fixed failure',
          BrowserAuthenticationFailure.sessionStartRejected,
        ),
      ),
    );

    messenger.setMockMethodCallHandler(_channel, (call) async {
      throw PlatformException(
        code: 'AUTH_CALLBACK_INVALID',
        message: 'raw callback details',
        details: 'private callback detail',
      );
    });
    await expectLater(
      PhotosBrowserAuthenticator().authenticate(
        Uri.https('home.example.org', '/authorize', {
          'redirect_uri': _redirect,
          'state': 'state-1',
        }),
      ),
      throwsA(
        isA<BrowserAuthenticationException>().having(
          (error) => error.failure,
          'fixed failure',
          BrowserAuthenticationFailure.invalidCallback,
        ),
      ),
    );

    messenger.setMockMethodCallHandler(_channel, (call) async {
      throw PlatformException(
        code: 'UNEXPECTED_NATIVE_ERROR',
        message: 'raw native text',
        details: 'private detail',
      );
    });
    await expectLater(
      PhotosBrowserAuthenticator().authenticate(
        Uri.https('home.example.org', '/authorize', {
          'redirect_uri': _redirect,
          'state': 'state-1',
        }),
      ),
      throwsA(
        isA<BrowserAuthenticationException>().having(
          (error) => error.failure,
          'fixed failure',
          BrowserAuthenticationFailure.sessionFailed,
        ),
      ),
    );
  });
}
