import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

const _home = 'https://home.example.org';
const _longEntered =
    'https://entered-server-with-a-very-long-host-name.household-photos.example.org';
const _longPublic =
    'https://public-server-with-a-very-long-host-name.household-photos.example.net';
const _entered = 'https://entered.example.org';
const _public = 'https://public.example.org';
final _useThePublic = 'Use ${shownAddress(Uri.parse(_public))}';
// As the sign-in step shows them.
const _shownHome = 'home.example.org';
const _shownPublic = 'public.example.org';

http.Response _json(Object body) => http.Response(
  jsonEncode(body),
  200,
  headers: {'content-type': 'application/json'},
);

/// A Stube server at [origin]; its discovery document names [publicUrl] when given.
Map<String, Object?> _discovery(
  String origin, {
  String name = 'Home',
  String? publicUrl,
  bool signIn = true,
}) => {
  'name': name,
  'version': '0.1.0',
  'public_url': ?publicUrl,
  'modules': const <Object?>[],
  if (signIn)
    'links': {
      'openid-configuration': '$origin/.well-known/openid-configuration',
    },
};

Map<String, Object?> _openId(String origin) => {
  'issuer': origin,
  'authorization_endpoint': '$origin/oauth/authorize',
  'token_endpoint': '$origin/oauth/token',
  'jwks_uri': '$origin/.well-known/jwks.json',
};

/// Serves the documents of the servers in [origins]; anything else is unreachable.
class _Network {
  _Network({
    Map<String, Map<String, Object?>>? discovery,
    this.gate,
    this.status = 200,
    this.fail = false,
  }) : discovery = discovery ?? {_home: _discovery(_home)};

  final Map<String, Map<String, Object?>> discovery;
  Completer<void>? gate;
  final int status;
  final bool fail;
  final requests = <Uri>[];

  /// Thrown by the next request, whatever it is, until a test clears it.
  Object? error;

  /// Thrown by requests to the origins this returns an error for.
  Object? Function(Uri url)? failOn;

  http.Client get client => MockClient((request) async {
    requests.add(request.url);
    await gate?.future;
    if (error != null) {
      throw error!;
    }
    final scoped = failOn?.call(request.url);
    if (scoped != null) {
      throw scoped;
    }
    if (fail) {
      throw http.ClientException('offline');
    }
    if (status != 200) {
      return http.Response('', status);
    }
    final origin = request.url.origin;
    return switch (request.url.path) {
      '/.well-known/stube' when discovery.containsKey(origin) => _json(
        discovery[origin]!,
      ),
      '/.well-known/openid-configuration' => _json(_openId(origin)),
      _ => http.Response('', 404),
    };
  });

  int get discoveryRequests =>
      requests.where((url) => url.path == '/.well-known/stube').length;
}

/// A server list this phone cannot write.
class _FullStorage extends InMemoryServerStorage {
  @override
  Future<void> save(List<Server> servers) =>
      throw const FileSystemException('SENTINEL /data/user/0/servers.json');
}

void main() {
  late InMemoryServerStorage storage;
  late List<String> announcements;

  setUp(() {
    storage = InMemoryServerStorage();
    announcements = [];
  });

  Future<void> pumpScreen(
    WidgetTester tester,
    _Network network, {
    bool dark = false,
    Future<String?> Function(Server server)? onAdded,
  }) async {
    tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler<dynamic>(
      SystemChannels.accessibility,
      (message) async {
        final map = message as Map<Object?, Object?>;
        if (map['type'] == 'announce') {
          announcements.add((map['data']! as Map)['message']! as String);
        }
        return null;
      },
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockDecodedMessageHandler(
        SystemChannels.accessibility,
        null,
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        theme: dark ? StubeTheme.dark() : StubeTheme.light(),
        home: ServerConnectScreen(
          registry: ServerRegistry.release(
            httpClient: network.client,
            storage: storage,
          ),
          signIn: (server, title, notice, useAnotherAddress) => SignInStep(
            server: server,
            title: title,
            notice: notice,
            onSignIn: () {},
            onUseAnotherAddress: useAnotherAddress,
          ),
          onAdded: onAdded,
        ),
      ),
    );
  }

  Finder field() => find.byType(TextField);
  Finder connectButton() => find.widgetWithText(FilledButton, 'Connect');
  bool disabled(WidgetTester tester, Finder button) =>
      tester.widget<FilledButton>(button).onPressed == null;

  Future<void> enter(WidgetTester tester, String address) async {
    await tester.enterText(field(), address);
    await tester.pump();
  }

  Future<void> connect(WidgetTester tester, String address) async {
    await enter(tester, address);
    await tester.ensureVisible(connectButton());
    await tester.pump();
    await tester.tap(connectButton());
    await tester.pumpAndSettle();
  }

  /// A 320 dp wide phone with the largest text size.
  void narrowAndLarge(WidgetTester tester) {
    tester.view.physicalSize = const Size(320, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  }

  /// Shows the address, then the switch prompt it leads to.
  Future<void> openPrompt(WidgetTester tester, _Network network) async {
    await pumpScreen(tester, network);
    await connect(tester, 'entered.example.org');
  }

  _Network switching({String entered = _entered, String public = _public}) =>
      _Network(
        discovery: {
          entered: _discovery(entered, publicUrl: public),
          public: _discovery(public, name: 'Public home'),
        },
      );

  group('the address field', () {
    testWidgets('empty_field_disables_connect', (tester) async {
      await pumpScreen(tester, _Network());

      expect(find.text('Find your Stube'), findsOneWidget);
      expect(disabled(tester, connectButton()), isTrue);

      await enter(tester, '   ');
      expect(disabled(tester, connectButton()), isTrue, reason: 'only spaces');

      await enter(tester, 'home.example.org');
      expect(disabled(tester, connectButton()), isFalse);
    });

    testWidgets('field_is_labelled_for_url_entry_and_autofill', (tester) async {
      final semantics = tester.ensureSemantics();
      await pumpScreen(tester, _Network());

      final input = tester.widget<TextField>(field());
      expect(input.keyboardType, TextInputType.url);
      expect(input.autofillHints, [AutofillHints.url]);
      expect(find.text('Server address'), findsOneWidget);
      expect(
        tester.getSemantics(find.bySemanticsLabel('Server address')).label,
        'Server address',
      );
      semantics.dispose();
    });
  });

  group('a refused address', () {
    const unreachable =
        'The app could not reach this server. Check the address and your connection, then try again.';
    final cases = <String, (String, _Network Function(), String)>{
      'not_https': (
        'http://home.example.org',
        _Network.new,
        'This address is not secure. Use one that starts with https://.',
      ),
      'not_a_stube_server': (
        'home.example.org',
        () => _Network(status: 404),
        'No Stube server answered at this address. Check the spelling and try again.',
      ),
      'unreachable': (
        'home.example.org',
        () => _Network(fail: true),
        unreachable,
      ),
      'server_error': (
        'home.example.org',
        () => _Network(status: 503),
        unreachable,
      ),
      'invalid_sign_in_configuration': (
        'home.example.org',
        () => _Network(discovery: {_home: _discovery(_home, signIn: false)}),
        'This server answered, but its sign-in setup is not valid, so the app cannot trust it.',
      ),
    };

    for (final entry in cases.entries) {
      testWidgets('${entry.key}_shows_its_message_and_announces_it_once', (
        tester,
      ) async {
        final semantics = tester.ensureSemantics();
        final (address, network, message) = entry.value;
        await pumpScreen(tester, network());

        await connect(tester, address);

        expect(
          find.descendant(of: field(), matching: find.text(message)),
          findsOneWidget,
          reason: 'inline, under the field',
        );
        expect(announcements, [message], reason: 'announced exactly once');
        final node = tester.getSemantics(
          find.bySemanticsLabel('Server address'),
        );
        expect(
          node.hint,
          message,
          reason: 'the field itself carries the error',
        );
        expect(
          tester
              .state<EditableTextState>(find.byType(EditableText))
              .widget
              .focusNode
              .hasFocus,
          isTrue,
          reason: 'focus is back on the field',
        );
        expect(await storage.load(), isEmpty, reason: 'nothing was saved');
        semantics.dispose();
      });
    }

    /// Every message the screen gives: its texts, and the label and hint of every node.
    /// What sits in the address field is the person's own typing and is not a message.
    List<String> messages(WidgetTester tester) {
      final said = <String>[
        for (final widget in tester.widgetList<Text>(find.byType(Text)))
          widget.data ?? widget.textSpan?.toPlainText() ?? '',
      ];
      void walk(SemanticsNode node) {
        said
          ..add(node.label)
          ..add(node.hint);
        node.visitChildren((child) {
          walk(child);
          return true;
        });
      }

      walk(
        tester
            .binding
            .renderViews
            .first
            .owner!
            .semanticsOwner!
            .rootSemanticsNode!,
      );
      return said;
    }

    testWidgets('a_server_this_phone_cannot_save_says_so_and_leaks_nothing', (
      tester,
    ) async {
      storage = _FullStorage();
      const message =
          "Couldn't save home.example.org on this phone. Try again.";
      final semantics = tester.ensureSemantics();
      await pumpScreen(tester, _Network());

      await connect(tester, 'https://home.example.org/invite/abc?token=SECRET');

      expect(
        find.descendant(of: field(), matching: find.text(message)),
        findsOneWidget,
      );
      expect(announcements, [message], reason: 'announced exactly once');
      for (final said in [...messages(tester), ...announcements]) {
        expect(said, isNot(contains('SENTINEL')));
        expect(said, isNot(contains('/data/user')));
        expect(said, isNot(contains('invite')), reason: 'a path is not echoed');
        expect(
          said,
          isNot(contains('SECRET')),
          reason: 'a token is not echoed',
        );
      }
      expect(
        tester
            .state<EditableTextState>(find.byType(EditableText))
            .widget
            .focusNode
            .hasFocus,
        isTrue,
        reason: 'focus is back on the field',
      );
      expect(
        connectButton(),
        findsOneWidget,
        reason: 'the person can try again',
      );
      expect(disabled(tester, connectButton()), isFalse);
      semantics.dispose();
    });

    testWidgets('a_switch_that_cannot_be_saved_names_only_the_new_origin', (
      tester,
    ) async {
      storage = _FullStorage();
      const message =
          "Couldn't save public.example.org on this phone. Try again.";
      final semantics = tester.ensureSemantics();
      await pumpScreen(tester, switching());
      await connect(
        tester,
        'https://entered.example.org/invite/abc?token=SECRET',
      );
      expect(find.text('Use public.example.org'), findsOneWidget);

      await tester.tap(find.text('Use public.example.org'));
      await tester.pumpAndSettle();

      expect(
        find.descendant(of: field(), matching: find.text(message)),
        findsOneWidget,
      );
      expect(announcements, [message]);
      for (final said in [...messages(tester), ...announcements]) {
        expect(said, isNot(contains('invite')));
        expect(said, isNot(contains('SECRET')));
        expect(said, isNot(contains('entered.example.org')));
      }
      semantics.dispose();
    });

    testWidgets('editing_the_address_clears_the_message', (tester) async {
      await pumpScreen(tester, _Network(status: 404));
      await connect(tester, 'home.example.org');
      expect(find.textContaining('No Stube server'), findsOneWidget);

      await enter(tester, 'home.example.or');

      expect(find.textContaining('No Stube server'), findsNothing);
    });
  });

  group('the public address prompt', () {
    testWidgets('shows_both_origins_and_the_two_choices', (tester) async {
      await openPrompt(tester, switching());

      expect(find.byType(AlertDialog), findsOneWidget);
      expect(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.text(shownAddress(Uri.parse(_entered))),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.text(shownAddress(Uri.parse(_public))),
        ),
        findsOneWidget,
      );
      expect(find.widgetWithText(FilledButton, _useThePublic), findsOneWidget);
      expect(find.widgetWithText(TextButton, 'Cancel'), findsOneWidget);
      expect(
        await storage.load(),
        isEmpty,
        reason: 'nothing before the choice',
      );
    });

    testWidgets('a_caller_that_throws_cannot_undo_a_saved_server', (
      tester,
    ) async {
      await pumpScreen(
        tester,
        _Network(),
        onAdded: (server) async => throw StateError('SENTINEL'),
      );

      await connect(tester, _home);

      expect(find.text(_shownHome), findsOneWidget);
      expect(tester.takeException(), isNull);
      expect((await storage.load()).single.origin, Uri.parse(_home));
    });

    testWidgets('what_the_caller_says_shows_quietly_on_the_step', (
      tester,
    ) async {
      await pumpScreen(
        tester,
        _Network(),
        onAdded: (server) async => 'Added, but SENTINEL note.',
      );

      await connect(tester, _home);

      expect(find.text('Added, but SENTINEL note.'), findsOneWidget);
    });

    testWidgets('use_connects_to_the_public_origin', (tester) async {
      final network = switching();
      await openPrompt(tester, network);

      await tester.tap(find.widgetWithText(FilledButton, _useThePublic));
      await tester.pumpAndSettle();

      expect(find.text(_shownPublic), findsOneWidget);
      expect(find.text('Found'), findsOneWidget);
      expect((await storage.load()).single.origin, Uri.parse(_public));
      expect(
        network.requests.map((url) => url.origin),
        contains(_public),
        reason: 'fetched again from the public address',
      );
    });

    testWidgets('cancel_keeps_the_field_and_saves_nothing', (tester) async {
      final network = switching();
      await openPrompt(tester, network);

      await tester.tap(find.widgetWithText(TextButton, 'Cancel'));
      await tester.pumpAndSettle();

      expect(find.byType(AlertDialog), findsNothing);
      expect(
        tester.widget<TextField>(field()).controller!.text,
        'entered.example.org',
      );
      expect(find.text('Found'), findsNothing);
      expect(disabled(tester, connectButton()), isFalse, reason: 'not busy');
      expect(await storage.load(), isEmpty);
      expect(
        network.requests.map((url) => url.origin),
        isNot(contains(_public)),
        reason: 'the public address was never contacted',
      );
    });
  });

  group('a failure on the public address', () {
    final failures = <String, (Object, String)>{
      'handshake': (
        const HandshakeException('boom-handshake host.internal'),
        'This server\'s security certificate can\'t be trusted.',
      ),
      'certificate': (
        const CertificateException('boom-certificate CN=secret'),
        'This server\'s security certificate can\'t be trusted.',
      ),
      'parse': (
        const FormatException('boom-parse <html>'),
        'Couldn\'t connect to this server. Try again.',
      ),
    };

    for (final entry in failures.entries) {
      testWidgets('${entry.key}_on_use_releases_busy_and_saves_nothing', (
        tester,
      ) async {
        final network = switching()
          ..failOn = (url) => url.origin == _public ? entry.value.$1 : null;
        await openPrompt(tester, network);

        await tester.tap(find.widgetWithText(FilledButton, _useThePublic));
        await tester.pumpAndSettle();

        final message = entry.value.$2;
        expect(find.byType(AlertDialog), findsNothing, reason: 'dialog closed');
        expect(find.text(message), findsOneWidget);
        expect(announcements, [message], reason: 'announced exactly once');
        expect(
          find.textContaining('boom'),
          findsNothing,
          reason: 'no raw text',
        );
        expect(find.text('Connecting…'), findsNothing);
        expect(await storage.load(), isEmpty, reason: 'registry unchanged');
        final input = tester.widget<TextField>(field());
        expect(input.controller!.text, 'entered.example.org', reason: 'kept');
        expect(input.readOnly, isFalse);
        expect(input.focusNode!.hasFocus, isTrue);

        network.failOn = null;
        await tester.tap(connectButton());
        await tester.pumpAndSettle();
        await tester.tap(find.widgetWithText(FilledButton, _useThePublic));
        await tester.pumpAndSettle();

        expect(find.text(_shownPublic), findsOneWidget);
        expect((await storage.load()).single.origin, Uri.parse(_public));
      });
    }

    testWidgets('a_late_failure_after_dispose_is_ignored', (tester) async {
      final network = switching();
      await openPrompt(tester, network);
      network.gate = Completer<void>();
      await tester.tap(find.widgetWithText(FilledButton, _useThePublic));
      await tester.pump();

      await tester.pumpWidget(const SizedBox());
      network.error = const HandshakeException('boom-late');
      network.gate!.complete();
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(announcements, isEmpty);
    });
  });

  group('long origins', () {
    Future<void> expectWrapped(WidgetTester tester, String origin) async {
      final finder = find.descendant(
        of: find.byType(AlertDialog).evaluate().isEmpty
            ? find.byType(Scaffold)
            : find.byType(AlertDialog),
        // Words that may break at a dot are read out whole.
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is Text &&
              (widget.semanticsLabel ?? widget.data) == origin,
        ),
      );
      expect(finder, findsOneWidget, reason: 'the whole origin is shown');
      final paragraph = tester.renderObject<RenderParagraph>(
        find.descendant(of: finder, matching: find.byType(RichText)),
      );
      expect(paragraph.didExceedMaxLines, isFalse, reason: 'not ellipsized');
      expect(paragraph.text.toPlainText().replaceAll('\u200B', ''), origin);
      expect(tester.getSize(finder).width, lessThanOrEqualTo(320));
      expect(
        tester.getSize(finder).height,
        greaterThan(paragraph.getMinIntrinsicHeight(double.infinity) * 1.5),
        reason: 'wrapped over several lines',
      );
    }

    testWidgets('the_prompt_wraps_both_origins_at_320dp_and_2x_text', (
      tester,
    ) async {
      narrowAndLarge(tester);
      await pumpScreen(
        tester,
        switching(entered: _longEntered, public: _longPublic),
      );
      await connect(tester, _longEntered);

      expect(tester.takeException(), isNull);
      await expectWrapped(tester, shownAddress(Uri.parse(_longEntered)));
      await expectWrapped(tester, shownAddress(Uri.parse(_longPublic)));
    });

    testWidgets('the_connected_state_wraps_a_long_origin', (tester) async {
      narrowAndLarge(tester);
      await pumpScreen(
        tester,
        _Network(discovery: {_longPublic: _discovery(_longPublic)}),
      );

      await connect(tester, _longPublic);

      expect(tester.takeException(), isNull);
      await expectWrapped(tester, shownAddress(Uri.parse(_longPublic)));
    });
  });

  group('a connected server', () {
    testWidgets('shows_the_origin_and_offers_sign_in', (tester) async {
      await pumpScreen(tester, _Network());

      await connect(tester, 'HOME.example.org:443');

      expect(find.text(_shownHome), findsOneWidget);
      final signIn = find.widgetWithText(FilledButton, 'Sign in with browser');
      expect(tester.widget<FilledButton>(signIn).onPressed, isNotNull);
      expect(field(), findsNothing);
      expect((await storage.load()).single.origin, Uri.parse(_home));
    });

    testWidgets('focus_moves_to_the_result_and_back_to_the_field', (
      tester,
    ) async {
      await pumpScreen(tester, _Network());
      await connect(tester, 'home.example.org');
      final focused = tester.binding.focusManager.primaryFocus!;
      expect(
        find.descendant(
          of: find.byWidget(focused.context!.widget),
          matching: find.text(_shownHome),
        ),
        findsOneWidget,
      );

      await tester.tap(find.text('Use a different address'));
      await tester.pumpAndSettle();

      expect(field(), findsOneWidget);
      expect(
        tester
            .state<EditableTextState>(find.byType(EditableText))
            .widget
            .focusNode
            .hasFocus,
        isTrue,
      );
    });
  });

  group('an unexpected failure', () {
    final failures = <String, (Object, String)>{
      'handshake': (
        const HandshakeException('boom-handshake host.internal'),
        'This server\'s security certificate can\'t be trusted.',
      ),
      'certificate': (
        const CertificateException('boom-certificate CN=secret'),
        'This server\'s security certificate can\'t be trusted.',
      ),
      'parse': (
        const FormatException('boom-parse <html>'),
        'Couldn\'t connect to this server. Try again.',
      ),
    };

    for (final entry in failures.entries) {
      testWidgets('${entry.key}_releases_busy_explains_and_allows_a_retry', (
        tester,
      ) async {
        final network = _Network()..error = entry.value.$1;
        await pumpScreen(tester, network);

        await connect(tester, 'home.example.org');

        final message = entry.value.$2;
        expect(find.text(message), findsOneWidget);
        expect(announcements, [message], reason: 'announced exactly once');
        expect(
          find.textContaining('boom'),
          findsNothing,
          reason: 'no raw text',
        );
        expect(find.textContaining('Exception'), findsNothing);
        expect(find.text('Connecting…'), findsNothing);
        expect(disabled(tester, connectButton()), isFalse);
        final input = tester.widget<TextField>(field());
        expect(input.readOnly, isFalse, reason: 'editable again');
        expect(input.focusNode!.hasFocus, isTrue);

        network.error = null;
        await tester.tap(connectButton());
        await tester.pumpAndSettle();

        expect(find.text(message), findsNothing);
        expect((await storage.load()).single.origin, Uri.parse(_home));
      });
    }

    testWidgets('a_late_completion_after_dispose_is_ignored', (tester) async {
      final network = _Network(gate: Completer<void>());
      await pumpScreen(tester, network);
      await enter(tester, 'home.example.org');
      await tester.tap(connectButton());
      await tester.pump();

      await tester.pumpWidget(const SizedBox());
      network.error = const HandshakeException('boom-late');
      network.gate!.complete();
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(announcements, isEmpty);
    });
  });

  group('while a request runs', () {
    testWidgets('a_double_tap_sends_one_request', (tester) async {
      final network = _Network(gate: Completer<void>());
      await pumpScreen(tester, network);
      await enter(tester, 'home.example.org');

      await tester.tap(connectButton());
      await tester.tap(connectButton(), warnIfMissed: false);
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.go);
      await tester.pump();

      expect(network.discoveryRequests, 1);
      final busy = find.widgetWithText(FilledButton, 'Connecting…');
      expect(busy, findsOneWidget);
      expect(tester.widget<FilledButton>(busy).onPressed, isNull);

      network.gate!.complete();
      await tester.pumpAndSettle();
      expect(network.discoveryRequests, 1);
      expect(find.text(_shownHome), findsOneWidget);
    });
  });

  group('layout and accessibility', () {
    for (final state in ['empty', 'error', 'connected']) {
      testWidgets('${state}_in_the_dark_theme_meets_contrast', (tester) async {
        final semantics = tester.ensureSemantics();
        final network = _Network(status: 404);
        await pumpScreen(tester, network, dark: true);
        if (state == 'error') {
          await connect(tester, 'home.example.org');
        }
        if (state == 'connected') {
          await pumpScreen(tester, _Network(), dark: true);
          await connect(tester, 'home.example.org');
        }

        await expectLater(tester, meetsGuideline(textContrastGuideline));
        semantics.dispose();
      });
    }

    final states = <String, Future<void> Function(WidgetTester)>{
      'empty': (tester) => pumpScreen(tester, _Network()),
      'error': (tester) async {
        await pumpScreen(tester, _Network(status: 404));
        await connect(tester, 'home.example.org');
      },
      'prompt': (tester) => openPrompt(tester, switching()),
      'connected': (tester) async {
        await pumpScreen(tester, _Network());
        await connect(tester, 'home.example.org');
      },
    };

    for (final entry in states.entries) {
      testWidgets('${entry.key}_does_not_overflow_at_320dp_and_2x_text', (
        tester,
      ) async {
        narrowAndLarge(tester);

        await entry.value(tester);
        await tester.pumpAndSettle();

        expect(tester.takeException(), isNull);
      });

      testWidgets('${entry.key}_meets_the_tap_target_and_contrast_guidelines', (
        tester,
      ) async {
        final semantics = tester.ensureSemantics();

        await entry.value(tester);
        await tester.pumpAndSettle();

        await expectLater(tester, meetsGuideline(androidTapTargetGuideline));
        await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
        await expectLater(tester, meetsGuideline(textContrastGuideline));
        semantics.dispose();
      });
    }
  });
}
