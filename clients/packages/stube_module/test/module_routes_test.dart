import 'package:flutter_test/flutter_test.dart';
import 'package:stube_module/stube_module.dart';

void main() {
  test('navigate_maps_module_relative_to_app_route', () {
    expect(appRoute('photos', '/asset/abc'), '/app/photos/asset/abc');
    expect(appRoute('photos', '/'), '/app/photos');
    expect(
      appRoute('photos', '/albums?sort=name'),
      '/app/photos/albums?sort=name',
    );
    expect(appRoute('photos', '/?tab=2'), '/app/photos?tab=2');
  });

  test('navigate_rejects_paths_that_leave_the_module', () {
    for (final path in [
      '/../files/x',
      '/a/./b',
      '/a//b',
      'asset/x',
      '',
      '//host',
    ]) {
      expect(() => appRoute('photos', path), throwsArgumentError, reason: path);
    }
  });

  test('app_route_maps_back_to_a_module_relative_path', () {
    expect(modulePath('photos', '/app/photos/asset/abc'), '/asset/abc');
    expect(modulePath('photos', '/app/photos'), '/');
    expect(modulePath('photos', '/app/photos?tab=2'), '/?tab=2');
    expect(modulePath('photos', '/app/photosx/asset'), isNull);
    expect(modulePath('photos', '/app/files/folder/1'), isNull);
    expect(modulePath('photos', '/photos/asset/abc'), isNull);
  });

  test('module_qualified_routes_gain_the_app_prefix', () {
    expect(appRouteOf('/photos/asset/abc'), '/app/photos/asset/abc');
  });

  group('fillRoute', () {
    test('keeps global ids readable and encodes everything else', () {
      expect(
        fillRoute('/photos/asset/{id}', {'id': 'stube:photos:asset:0190'}),
        '/photos/asset/stube:photos:asset:0190',
      );
      expect(fillRoute('/f/{id}', {'id': 'a b/c'}), '/f/a%20b%2Fc');
    });

    test('refuses a missing or dot value', () {
      expect(() => fillRoute('/f/{id}', {}), throwsArgumentError);
      expect(() => fillRoute('/f/{id}', {'id': '..'}), throwsArgumentError);
      expect(() => fillRoute('/f/{id}', {'id': ''}), throwsArgumentError);
    });
  });
}
