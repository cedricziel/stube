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
    final found = moduleDestinations([
      item('music', surface: nav('music', 'music')),
      item('photos', surface: nav('Photos', 'image')),
      item('files', surface: nav('Files', 'folder')),
    ]);

    expect(found.map((d) => d.name), ['Files', 'music', 'Photos']);
    expect(found.map((d) => d.id), ['files', 'music', 'photos']);
  });

  test('a_name_is_the_one_for_the_language_or_the_only_one', () {
    ModuleItem named(String id, String name, Object? names) => item(
      id,
      surface: {
        'nav': {'name': name, 'icon': 'folder', 'names': names},
      },
    );
    final modules = [
      named('files', 'Files', {'de': 'Dateien', 'de-x-formal': ' ', 'fr': 7}),
      named('photos', 'Photos', {'DE': 'Fotos', 'de-x-formal': 'Ihre Fotos'}),
      named('calendar', 'Calendar', 'not-an-object'),
    ];
    List<String> names(String? language) => [
      for (final one in moduleDestinations(modules, language: language))
        one.name,
    ];

    expect(names(null), ['Calendar', 'Files', 'Photos']);
    expect(names('en'), ['Calendar', 'Files', 'Photos']);
    expect(names('fr'), ['Calendar', 'Files', 'Photos']);
    expect(names('de'), ['Calendar', 'Dateien', 'Fotos']);
    expect(names('de-x-formal'), ['Calendar', 'Dateien', 'Ihre Fotos']);
  });

  test('a_module_that_is_off_or_has_no_nav_entry_adds_no_destination', () {
    final found = moduleDestinations([
      item('music', enabled: false),
      item('files', surface: {'routes': <String>[]}),
      item('photos', surface: {'nav': 'not-an-object'}),
      item('notes', surface: nav('  ', 'file-text')),
      item('calendar', surface: nav('Calendar', 'calendar')),
    ]);

    expect(found.map((d) => d.id), ['calendar']);
  });

  test('an_app_of_a_module_is_a_destination_of_its_own', () {
    Map<String, Object?> app(Object? id, String name) => {
      'id': id,
      'routes': ['/$id'],
      ...nav(name, 'file-text'),
    };
    final files = {
      ...nav('Files', 'folder'),
      'apps': [app('notes', 'Notes')],
    };

    final on = withApps([item('files', surface: files)]);
    expect(moduleDestinations(on).map((d) => (d.id, d.name, d.icon)), [
      ('files', 'Files', 'folder'),
      ('notes', 'Notes', 'file-text'),
    ]);
    expect(on.last.version, '0.1.0');
    // Links to its pages are checked against them.
    expect(on.last.surface?['routes'], ['/notes']);

    // Off with its module, and never in the place of another module.
    expect(
      withApps([item('files', enabled: false, surface: files)]),
      hasLength(1),
    );
    final odd = [
      item('photos', surface: nav('Photos', 'photos')),
      item(
        'files',
        surface: {
          'apps': [
            app('photos', 'Fake'),
            app('../x', 'Bad'),
            app(7, 'Bad'),
            'x',
          ],
        },
      ),
    ];
    expect(withApps(odd).map((m) => m.id), ['photos', 'files']);
    expect(
      withApps([
        item('files', surface: {'apps': 'x'}),
      ]),
      hasLength(1),
    );
  });
}
