import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/page_handoff.dart';
import 'package:stube_core/stube_core.dart';

import 'support/household_server.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('mac_declares_the_page_activity', () {
    for (final platform in ['ios', 'macos']) {
      expect(
        File('$platform/Runner/Info.plist').readAsStringSync(),
        matches(
          RegExp(
            r'<key>NSUserActivityTypes</key>\s*<array>\s*'
            r'<string>dev\.stube\.general\.page</string>\s*</array>',
          ),
        ),
        reason: platform,
      );
    }
  });

  test('a_route_that_would_not_open_gives_the_start_page', () {
    final files = ModuleItem.fromJson(
      navModule('files', 'Files', routes: ['/files/folder/{id}']),
    );
    final origin = Uri.parse('https://home.example.org');
    for (final odd in ['x%2Fy', '%2e%2e', '']) {
      expect(
        handoffAddress(origin, files, '/folder/$odd'),
        Uri.parse('https://home.example.org/app/files'),
        reason: odd,
      );
    }
  });

  test('an_address_carries_no_query_or_fragment', () {
    final files = ModuleItem.fromJson(
      navModule('files', 'Files', routes: ['/files/folder/{id}']),
    );
    final origin = Uri.parse('https://home.example.org');
    for (final extra in ['', '?q=salary', '#salary', '?q=a#salary']) {
      expect(
        handoffAddress(origin, files, '/folder/one$extra'),
        Uri.parse('https://home.example.org/app/files/folder/one'),
      );
    }
  });

  test('only_apple_platforms_are_offered_a_page', () async {
    final offered = <Object?>[];
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    const channel = MethodChannel('dev.stube.general/handoff');
    messenger.setMockMethodCallHandler(channel, (call) async {
      offered.add((call.method, call.arguments));
      return null;
    });
    addTearDown(() {
      debugDefaultTargetPlatformOverride = null;
      messenger.setMockMethodCallHandler(channel, null);
    });
    final page = Uri.parse('https://home.example.org/app/files');
    for (final platform in TargetPlatform.values) {
      debugDefaultTargetPlatformOverride = platform;
      await offerPageThroughHandoff(page);
    }
    expect(offered, [('offer', '$page'), ('offer', '$page')]);
    await offerPageThroughHandoff(null);
    expect(offered, hasLength(2), reason: 'the last platform has no Handoff');
  });
}
