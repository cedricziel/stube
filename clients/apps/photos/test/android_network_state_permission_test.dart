// Why the Photos manifest declares ACCESS_NETWORK_STATE, and nothing more for it: the backup
// policy (mobile-apps D7) must know whether the phone is on Wi-Fi, mobile data, a metered or a
// roaming network, and Android only tells an app that through `ConnectivityManager`, which
// needs this ordinary install-time permission (no runtime prompt). The exact set of permissions
// of the manifest is guarded elsewhere (`photo_library_declarations_test.dart`).
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

void main() {
  final manifest = File('android/app/src/main/AndroidManifest.xml')
      .readAsStringSync();
  final tags = RegExp(r'<uses-permission\b([^>]*?)/?>')
      .allMatches(manifest.replaceAll(RegExp(r'<!--[\s\S]*?-->'), ''))
      .map((m) => m.group(1)!)
      .toList();

  test(
    'the_manifest_declares_access_network_state_once_without_conditions',
    () {
      final network = tags
          .where((t) => t.contains('android.permission.ACCESS_NETWORK_STATE'))
          .toList();

      expect(network, hasLength(1));
      expect(
        RegExp(r'android:(\w+)=').allMatches(network.single).map((m) => m[1]),
        ['name'],
        reason: 'no SDK limit and no other attribute',
      );
    },
  );

  test('the_network_state_read_adds_no_other_network_or_phone_permission', () {
    for (final name in [
      'ACCESS_WIFI_STATE',
      'CHANGE_NETWORK_STATE',
      'CHANGE_WIFI_STATE',
      'READ_PHONE_STATE',
      'READ_PRIVILEGED_PHONE_STATE',
      'ACCESS_FINE_LOCATION',
      'ACCESS_COARSE_LOCATION',
      'NEARBY_WIFI_DEVICES',
    ]) {
      expect(
        tags.where((t) => t.contains('android.permission.$name')),
        isEmpty,
        reason: name,
      );
    }
  });

  test('the_permission_is_explained_in_the_manifest', () {
    expect(manifest, contains('ACCESS_NETWORK_STATE'));
    expect(manifest, contains('install-time'));
  });
}
