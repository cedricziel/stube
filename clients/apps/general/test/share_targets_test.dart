import 'package:flutter_test/flutter_test.dart';
import 'package:general/sharing/share_targets.dart';

Map<String, Object?> module(
  String id, {
  String? name,
  bool authorized = true,
  bool bundle = true,
  List<String>? routes,
  List<List<String>> targets = const [],
}) => {
  'id': id,
  'version': '0.1.0',
  'authorized': authorized,
  'bundle': bundle ? {'contract': '^1'} : null,
  'surface': {
    'nav': {'name': name ?? id, 'icon': id},
    'routes': routes ?? ['/$id', for (final t in targets) t[1]],
    'open_with': <Object>[],
    'share_targets': [
      for (final t in targets) {'mime': t[0], 'route': t[1]},
    ],
  },
};

Map<String, Object?> manifest(List<Map<String, Object?>> modules) => {
  'contract': '1.2.0',
  'modules': modules,
};

void main() {
  const pdf = ['application/pdf'];

  test('a_module_matching_every_type_is_a_target', () {
    final found = shareTargets(
      manifest([
        module(
          'files',
          name: 'Files',
          targets: [
            ['*/*', '/files/save'],
          ],
        ),
      ]),
      pdf,
    );
    expect(found, hasLength(1));
    expect(found.single.moduleId, 'files');
    expect(found.single.name, 'Files');
    expect(found.single.route, '/files/save');
    expect(found.single.path, '/save');
  });

  test('a_type_pattern_must_fit_every_shared_type', () {
    final m = manifest([
      module(
        'photos',
        targets: [
          ['image/*', '/photos/add'],
        ],
      ),
    ]);
    expect(shareTargets(m, ['image/png']), hasLength(1));
    expect(shareTargets(m, ['image/png', 'application/pdf']), isEmpty);
    expect(shareTargets(m, pdf), isEmpty);
  });

  test('no_matching_module_offers_none', () {
    expect(shareTargets(manifest([module('music')]), pdf), isEmpty);
    expect(shareTargets(manifest(const []), pdf), isEmpty);
    expect(shareTargets(const {}, pdf), isEmpty);
    expect(shareTargets({'modules': 'nope'}, pdf), isEmpty);
  });

  test('an_unauthorized_module_is_not_a_target', () {
    final found = shareTargets(
      manifest([
        module(
          'files',
          authorized: false,
          targets: [
            ['*/*', '/files/save'],
          ],
        ),
      ]),
      pdf,
    );
    expect(found, isEmpty);
  });

  test('a_module_without_a_bundle_is_not_a_target', () {
    final found = shareTargets(
      manifest([
        module(
          'files',
          bundle: false,
          targets: [
            ['*/*', '/files/save'],
          ],
        ),
      ]),
      pdf,
    );
    expect(found, isEmpty);
  });

  test('a_route_the_module_does_not_list_is_not_a_target', () {
    final found = shareTargets(
      manifest([
        module(
          'files',
          routes: ['/files'],
          targets: [
            ['*/*', '/files/save'],
          ],
        ),
      ]),
      pdf,
    );
    expect(found, isEmpty);
  });

  test('several_matching_modules_are_all_offered', () {
    final found = shareTargets(
      manifest([
        module(
          'notes',
          name: 'Notes',
          targets: [
            ['application/pdf', '/notes/attach'],
          ],
        ),
        module(
          'files',
          name: 'Files',
          targets: [
            ['*/*', '/files/save'],
          ],
        ),
      ]),
      pdf,
    );
    expect([for (final t in found) t.moduleId], ['files', 'notes']);
  });

  test('the_closest_route_of_a_module_wins', () {
    final found = shareTargets(
      manifest([
        module(
          'files',
          targets: [
            ['*/*', '/files/save'],
            ['application/pdf', '/files/save-pdf'],
          ],
        ),
      ]),
      pdf,
    );
    expect(found.single.route, '/files/save-pdf');
  });

  test('a_route_with_a_parameter_or_a_dot_segment_is_refused', () {
    for (final route in [
      '/files/{id}',
      '/files/../admin',
      '/files/./save',
      '/files/save?x=1',
      '/files/save#top',
      '/files//save',
      '/files',
      '/music/save',
      'files/save',
      r'/files/sa\ve',
      '/files/%2e%2e/save',
    ]) {
      final found = shareTargets(
        manifest([
          module(
            'files',
            routes: [route],
            targets: [
              ['*/*', route],
            ],
          ),
        ]),
        pdf,
      );
      expect(found, isEmpty, reason: route);
    }
  });

  test('a_type_that_is_not_type_slash_subtype_matches_nothing', () {
    final m = manifest([
      module(
        'files',
        targets: [
          ['*/*', '/files/save'],
        ],
      ),
    ]);
    for (final type in ['', '*/*', 'pdf', 'application/', 'a/b/c']) {
      expect(shareTargets(m, [type]), isEmpty, reason: type);
    }
    expect(shareTargets(m, const []), isEmpty);
  });
}
