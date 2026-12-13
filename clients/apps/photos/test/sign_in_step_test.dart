import 'dart:ui' show Tristate;

import 'package:flutter/semantics.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:photos/sign_in_step.dart';
import 'package:stube_ui/stube_ui.dart';

import 'support/app_fixture.dart';

void main() {
  Future<void> pump(WidgetTester tester, {VoidCallback? onSignIn}) =>
      tester.pumpWidget(
        MaterialApp(
          theme: StubeTheme.light(),
          home: Scaffold(
            body: SignInStep(
              server: serverAt(home),
              title: 'Sign in to $home',
              onSignIn: onSignIn,
              onUseAnotherAddress: () {},
            ),
          ),
        ),
      );

  Finder signIn() => find.bySemanticsLabel('Sign in');

  testWidgets('an_enabled_sign_in_is_one_node_with_a_tap_that_signs_in', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    var taps = 0;
    await pump(tester, onSignIn: () => taps++);

    expect(signIn(), findsOneWidget);
    final node = tester.getSemantics(signIn());
    expect(node.getSemanticsData().hasAction(SemanticsAction.tap), isTrue);
    expect(node.getSemanticsData().flagsCollection.isEnabled, Tristate.isTrue);
    tester.semantics.tap(find.semantics.byLabel('Sign in'));
    await tester.pump();

    expect(taps, 1);
    semantics.dispose();
  });

  testWidgets('a_disabled_sign_in_is_one_node_with_no_tap_and_not_enabled', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await pump(tester);

    expect(signIn(), findsOneWidget);
    final data = tester.getSemantics(signIn()).getSemanticsData();
    expect(data.hasAction(SemanticsAction.tap), isFalse);
    expect(data.flagsCollection.isEnabled, isNot(Tristate.isTrue));
    semantics.dispose();
  });
}
