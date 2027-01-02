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
    Map<String, Object> zone = {'name': 'Europe/Berlin', 'offset': 3600};
    answer((call) async => call.method == 'now' ? zone : null);
    expect(await deviceZone(), (
      name: 'Europe/Berlin',
      offset: const Duration(hours: 1),
    ));
    zone = {'name': 'Asia/Tokyo', 'offset': 32400};
    expect(await deviceZone(), (
      name: 'Asia/Tokyo',
      offset: const Duration(hours: 9),
    ));
  });

  test('a_device_that_does_not_say_has_no_zone', () async {
    expect(await deviceZone(), isNull);
    answer((_) async => {'name': '', 'offset': 0});
    expect(await deviceZone(), isNull);
    answer((_) async => throw PlatformException(code: 'unknown'));
    expect(await deviceZone(), isNull);
  });
}
