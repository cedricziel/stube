import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/stube_module.dart';

import 'support/fake_context.dart';
import 'support/manifest_fixtures.dart';

UiManifest _manifest(List<Map<String, Object?>> modules) =>
    UiManifest.fromJson(manifestJson(modules));

void main() {
  test('incompatible_bundle_offers_browser', () {
    final registry = ModuleHostRegistry([]);
    final module = manifestModule('photos', bundleContract: '^2');
    final hosts = registry.select(_manifest([module]));
    expect(hosts.single, isA<BrowserHost>());
  });

  test('malformed_module_rejects_the_manifest_with_a_format_error', () {
    final module = manifestModule('photos')..remove('authorized');
    expect(() => _manifest([module]), throwsFormatException);
  });

  test('compatible_native_module_preferred', () {
    const photos = FakeNativeModule('photos');
    final registry = ModuleHostRegistry([photos]);

    final hosts = registry.select(_manifest([manifestModule('photos')]));

    expect(hosts.single, isA<NativeHost>());
    expect((hosts.single as NativeHost).native, same(photos));
  });

  test('incompatible_native_falls_back_to_web', () {
    final registry = ModuleHostRegistry([
      const FakeNativeModule('photos', contract: '^2'),
    ]);

    final hosts = registry.select(_manifest([manifestModule('photos')]));

    expect(hosts.single, isA<WebHost>());
  });

  test('a native range that cannot be read never matches', () {
    final registry = ModuleHostRegistry([
      const FakeNativeModule('photos', contract: '>=1'),
    ]);

    final hosts = registry.select(_manifest([manifestModule('photos')]));

    expect(hosts.single, isA<WebHost>());
  });

  test('bundle_null_offers_browser', () {
    final registry = ModuleHostRegistry([
      const FakeNativeModule('photos', contract: '^2'),
    ]);

    final hosts = registry.select(
      _manifest([
        manifestModule('photos', bundleContract: null),
        manifestModule('notes', bundleContract: null),
      ]),
    );

    expect(hosts, everyElement(isA<BrowserHost>()));
  });

  test('native_serves_a_module_without_a_web_bundle', () {
    final registry = ModuleHostRegistry([const FakeNativeModule('photos')]);

    final hosts = registry.select(
      _manifest([manifestModule('photos', bundleContract: null)]),
    );

    expect(hosts.single, isA<NativeHost>());
  });

  test('unauthorized_module_is_forbidden_even_with_a_native_module', () {
    final registry = ModuleHostRegistry([const FakeNativeModule('photos')]);

    final hosts = registry.select(
      _manifest([manifestModule('photos', authorized: false)]),
    );

    expect(hosts.single, isA<ForbiddenHost>());
  });

  test('hosts_keep_manifest_order_and_ignore_unlisted_native_modules', () {
    final registry = ModuleHostRegistry([
      const FakeNativeModule('photos'),
      const FakeNativeModule('music'),
    ]);

    final hosts = registry.select(
      _manifest([manifestModule('files'), manifestModule('photos')]),
    );

    expect(hosts.map((h) => h.module.id), ['files', 'photos']);
    expect(hosts.map((h) => h.runtimeType), [WebHost, NativeHost]);
  });

  test('two_native_modules_with_one_id_are_refused', () {
    expect(
      () => ModuleHostRegistry([
        const FakeNativeModule('photos'),
        const FakeNativeModule('photos'),
      ]),
      throwsArgumentError,
    );
  });

  group('satisfiesContract', () {
    test('caret ranges follow the web shell', () {
      expect(satisfiesContract('^1', '1.1.0'), isTrue);
      expect(satisfiesContract('^1.1', '1.1.0'), isTrue);
      expect(satisfiesContract('^1.2', '1.1.0'), isFalse);
      expect(satisfiesContract('^1.1.1', '1.1.0'), isFalse);
      expect(satisfiesContract('^2', '1.1.0'), isFalse);
      expect(satisfiesContract('^0.1', '0.2.0'), isFalse);
      expect(satisfiesContract('^1', 'latest'), isFalse);
      expect(satisfiesContract('1', '1.1.0'), isFalse);
    });
  });
}
