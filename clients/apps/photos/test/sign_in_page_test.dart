import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:jose_plus/jose.dart';
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';
import 'support/consent_fixture.dart';
import 'support/identity_fixture.dart';

const _notice = 'You chose to follow this server.';

/// How the sign-in step is laid out and what it tells a screen reader, not what it decides.
void main() {
  late JsonWebKey key;
  late Consent c;

  setUpAll(() => key = JsonWebKey.generate('RS256', keyBitLength: 2048));
  setUp(() async {
    c = Consent(key);
    await c.setUp();
  });
  tearDown(() => c.tearDown());

  Future<void> withSemantics(
    WidgetTester tester,
    Future<void> Function() body,
  ) async {
    final handle = tester.ensureSemantics();
    try {
      await body();
    } finally {
      handle.dispose();
    }
  }

  void phone(WidgetTester tester, {double width = 320, double textScale = 1}) {
    tester.view.physicalSize = Size(width, 640);
    tester.view.devicePixelRatio = 1;
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearTextScaleFactorTestValue);
  }

  /// The step on its own, under a scaffold as a host gives it.
  Future<void> pumpStep(
    WidgetTester tester, {
    VoidCallback? onSignIn,
    String? notice,
    String? declineLabel,
    bool busy = false,
  }) => tester.pumpWidget(
    MaterialApp(
      theme: StubeTheme.light(),
      home: Scaffold(
        body: SignInStep(
          server: serverAt(home),
          title: 'Sign in to ${shownAddress(Uri.parse(home))}',
          notice: notice,
          onSignIn: onSignIn,
          declineLabel: declineLabel,
          onDecline: declineLabel == null ? null : () {},
          busy: busy,
          onUseAnotherAddress: () {},
        ),
      ),
    ),
  );

  Finder signInButton() => find.widgetWithText(FilledButton, 'Sign in');

  testWidgets('sign_in_step_fits_320dp_at_2x_with_every_exit', (tester) async {
    phone(tester, textScale: 2);
    await c.followHomeWithDan(tester);
    final sessions = c.phone.sessions();
    await real(
      tester,
      () => sessions.adopt(
        serverAt(home),
        signedIn(account: carlSubject, name: 'Carl', sid: 'sid-carl'),
      ),
    );
    await real(tester, () async {
      for (var i = 0; i < 4; i++) {
        await sessions.adopt(
          serverAt(home),
          signedIn(
            account: 'stube:identity:account:extra-$i',
            name: 'Account $i',
            sid: 'sid-extra-$i',
          ),
        );
      }
    });
    await c.pumpApp(tester);

    expect(c.text(_notice), findsOneWidget);
    expect(tester.takeException(), isNull, reason: 'no overflow');
    await tester.ensureVisible(signInButton());
    await tester.pump();
    final signIn = tester.getRect(signInButton());
    expect(signIn.left, greaterThanOrEqualTo(0));
    expect(signIn.right, lessThanOrEqualTo(320));
    expect(signIn.bottom, lessThanOrEqualTo(640), reason: 'in view');
    // The open choices sit in their own scrolling list, capped at 40% of the page. One
    // choice at this size can be taller than that list, so it only has to start in view.
    final exits = <Finder, bool>{
      find.ancestor(
        of: find.byWidgetPredicate(
          (widget) =>
              widget is Text &&
              (widget.semanticsLabel ?? widget.data) ==
                  "Don't follow ${shownAddress(Uri.parse(home))}",
        ),
        matching: find.byType(TextButton),
      ): true,
      c.textButton('Use a different address'): true,
      find.ancestor(of: c.openDan(), matching: find.byType(TextButton)): false,
      find.ancestor(
        of: c.textContaining('Open Carl'),
        matching: find.byType(TextButton),
      ): false,
    };
    for (final MapEntry(key: exit, value: whole) in exits.entries) {
      await tester.ensureVisible(exit);
      await tester.pump();
      final rect = tester.getRect(exit);
      expect(rect.left, greaterThanOrEqualTo(0));
      expect(rect.right, lessThanOrEqualTo(320));
      expect(rect.top, greaterThanOrEqualTo(0));
      expect(rect.top, lessThan(640));
      if (whole) expect(rect.bottom, lessThanOrEqualTo(640));
      final viewport = tester.getRect(
        find
            .ancestor(of: exit, matching: find.byType(SingleChildScrollView))
            .first,
      );
      expect(viewport.contains(tester.getCenter(exit)), isTrue);
      expect(
        tester.getSize(exit).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
      );
      expect(
        exit.hitTestable(),
        findsOneWidget,
        reason: 'the center of each choice can be tapped after scrolling',
      );
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('account_choices_do_not_compete_for_primary_scroll_actions', (
    tester,
  ) async {
    await c.followHomeWithDan(tester);
    await real(
      tester,
      () => c.phone.sessions().adopt(
        serverAt(home),
        signedIn(account: carlSubject, name: 'Carl', sid: 'sid-carl'),
      ),
    );
    await c.pumpApp(tester);

    final controller = PrimaryScrollController.of(
      tester.element(find.byType(SignInStep)),
    );
    expect(controller.positions, hasLength(1));
  });

  testWidgets('sign_in_is_full_width_and_at_least_48dp', (tester) async {
    phone(tester);
    await pumpStep(
      tester,
      declineLabel: "Don't follow ${shownAddress(Uri.parse(home))}",
      onSignIn: () {},
    );
    final tokens = Theme.of(tester.element(signInButton()))
        .extension<StubeTokens>()!;

    for (final button in [
      signInButton(),
      find.widgetWithText(
        TextButton,
        "Don't follow ${shownAddress(Uri.parse(home))}",
      ),
      find.widgetWithText(TextButton, 'Use a different address'),
    ]) {
      expect(tester.getSize(button).width, 320 - 2 * tokens.space6);
      expect(
        tester
            .getSize(
              find
                  .descendant(of: button, matching: find.byType(Material))
                  .first,
            )
            .height,
        greaterThanOrEqualTo(tokens.controlLg),
      );
      expect(
        tester.getSize(button).height,
        greaterThanOrEqualTo(kMinInteractiveDimension),
      );
    }
  });

  testWidgets('heading_takes_focus_and_is_a_header', (tester) async {
    await withSemantics(tester, () async {
      await pumpStep(tester, onSignIn: () {});

      final heading = find.text('Sign in to ${shownAddress(Uri.parse(home))}');
      final flags = tester
          .getSemantics(heading)
          .getSemanticsData()
          .flagsCollection;
      expect(flags.isHeader, isTrue);
      expect(flags.isLiveRegion, isTrue);
      expect(
        Focus.of(tester.element(heading)).hasPrimaryFocus,
        isTrue,
        reason: 'the heading takes focus when the step appears',
      );
    });
  });

  testWidgets('focus_returns_to_sign_in_after_an_attempt', (tester) async {
    await c.followHomeWithDan(tester);
    await c.pumpApp(tester);
    c.browser.answer = FakeBrowser.close;

    await tester.tap(c.signIn());
    const said =
        "Sign-in didn't complete. Try again if you still want to sign in.";
    await settle(tester, done: () => c.text(said).evaluate().isNotEmpty);
    await elapse(tester);

    expect(c.text(said), findsOneWidget);
    expect(tester.widget<FilledButton>(c.signIn()).focusNode!.hasFocus, isTrue);
  });

  testWidgets('notice_is_in_one_live_node', (tester) async {
    await withSemantics(tester, () async {
      await c.followHomeWithDan(tester);
      await c.pumpApp(tester);

      final nodes = <SemanticsNode>[];
      void walk(SemanticsNode node) {
        if ([
          node.label,
          node.value,
          node.hint,
        ].any((t) => t.contains(_notice))) {
          nodes.add(node);
        }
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
      expect(nodes, hasLength(1));
      expect(
        nodes.single.getSemanticsData().flagsCollection.isLiveRegion,
        isTrue,
      );
      expect(
        find.byWidgetPredicate((w) => w is StubeIcon && w.name == 'info'),
        findsOneWidget,
      );
    });
  });

  testWidgets('busy_disables_the_same_controls_as_before', (tester) async {
    bool enabled(Finder button) => switch (tester.widget(button)) {
      TextButton(:final onPressed) => onPressed != null,
      FilledButton(:final onPressed) => onPressed != null,
      _ => false,
    };

    await pumpStep(
      tester,
      declineLabel: "Don't follow ${shownAddress(Uri.parse(home))}",
      onSignIn: () {},
    );
    expect(enabled(signInButton()), isTrue);
    expect(
      enabled(
        find.widgetWithText(
          TextButton,
          "Don't follow ${shownAddress(Uri.parse(home))}",
        ),
      ),
      isTrue,
    );
    expect(
      enabled(find.widgetWithText(TextButton, 'Use a different address')),
      isTrue,
    );

    await pumpStep(
      tester,
      declineLabel: "Don't follow ${shownAddress(Uri.parse(home))}",
      busy: true,
    );
    expect(enabled(signInButton()), isFalse, reason: 'no sign-in to start');
    expect(
      enabled(
        find.widgetWithText(
          TextButton,
          "Don't follow ${shownAddress(Uri.parse(home))}",
        ),
      ),
      isFalse,
    );
    expect(
      enabled(find.widgetWithText(TextButton, 'Use a different address')),
      isFalse,
    );
  });
}
