import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:general/device_zone.dart';

void main() {
  final messages =
      TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;

  void answer(Future<Object?> Function(MethodCall)? handler) =>
      messages.setMockMethodCallHandler(deviceZoneChannel, handler);

  tearDown(() => answer(null));

  test('a_changed_zone_is_read_again', () async {
    var zone = 'Europe/Berlin';
    answer((call) async => call.method == 'name' ? zone : null);
    expect(await deviceZone(), 'Europe/Berlin');
    zone = 'Asia/Tokyo';
    expect(await deviceZone(), 'Asia/Tokyo');
  });

  test('a_device_that_does_not_say_has_no_zone', () async {
    expect(await deviceZone(), isNull);
    answer((_) async => '');
    expect(await deviceZone(), isNull);
    answer((_) async => throw PlatformException(code: 'unknown'));
    expect(await deviceZone(), isNull);
  });
}
