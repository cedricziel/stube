import 'package:stube_api/stube_api.dart';
import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

ModuleItem item(
  String id, {
  bool enabled = true,
  Map<String, Object?>? surface,
}) => ModuleItem(
  enabled: enabled,
  id: id,
  protocols: const [],
  surface: surface,
  version: '0.1.0',
);

Map<String, Object?> nav(String name, String icon) => {
  'nav': {'name': name, 'icon': icon},
};

void main() {
  test('destinations_are_sorted_by_name_not_by_the_servers_order', () {
    final found = moduleDestinations(
      ModulesPage(
        items: [
          item('music', surface: nav('music', 'music')),
          item('photos', surface: nav('Photos', 'image')),
          item('files', surface: nav('Files', 'folder')),
        ],
      ),
    );

    expect(found.map((d) => d.name), ['Files', 'music', 'Photos']);
    expect(found.map((d) => d.id), ['files', 'music', 'photos']);
  });

  test('a_module_that_is_off_or_has_no_nav_entry_adds_no_destination', () {
    final found = moduleDestinations(
      ModulesPage(
        items: [
          item('music', enabled: false),
          item('files', surface: {'routes': <String>[]}),
          item('photos', surface: {'nav': 'not-an-object'}),
          item('notes', surface: nav('  ', 'file-text')),
          item('calendar', surface: nav('Calendar', 'calendar')),
        ],
      ),
    );

    expect(found.map((d) => d.id), ['calendar']);
  });
}
