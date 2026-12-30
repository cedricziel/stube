// The pictures of the Backup page come from the phone alone: on an iPhone they are read by the
// app's own call with network access off, because photo_manager always allows it.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/item_picture.dart';

const _own = MethodChannel('dev.stube.photos/thumbnails');
const _plugin = MethodChannel('com.fluttercandies/photo_manager');

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  final own = <MethodCall>[];
  final plugin = <MethodCall>[];
  Object? answer;

  setUp(() {
    own.clear();
    plugin.clear();
    answer = Uint8List.fromList([1, 2, 3]);
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(_own, (call) async {
      own.add(call);
      return answer;
    });
    messenger.setMockMethodCallHandler(_plugin, (call) async {
      plugin.add(call);
      return null;
    });
    addTearDown(() {
      messenger.setMockMethodCallHandler(_own, null);
      messenger.setMockMethodCallHandler(_plugin, null);
    });
  });

  test('a_thumbnail_on_the_iphone_never_downloads_from_icloud', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);

    final picture = await const BackupItemPictures().thumbnail('A/L0/001');

    expect(picture, [1, 2, 3]);
    expect(own.single.method, 'read');
    expect(own.single.arguments, {'id': 'A/L0/001', 'side': 200});
    expect(plugin, isEmpty, reason: 'the plugin allows the download');
    final native = File('ios/Runner/ThumbnailChannel.swift').readAsStringSync();
    expect(native, contains('isNetworkAccessAllowed = false'));
    expect(native, isNot(contains('isNetworkAccessAllowed = true')));
  });

  test('a_thumbnail_that_is_not_on_the_phone_is_none', () async {
    debugDefaultTargetPlatformOverride = TargetPlatform.iOS;
    addTearDown(() => debugDefaultTargetPlatformOverride = null);
    answer = null;

    expect(await const BackupItemPictures().thumbnail('A/L0/001'), isNull);
    expect(plugin, isEmpty);
  });
}
