/// A manifest module entry as `GET /api/v1/ui/manifest` serves it.
Map<String, Object?> manifestModule(
  String id, {
  String? bundleContract = '^1',
  bool authorized = true,
  List<Map<String, String>> openWith = const [],
  List<String> routes = const [],
  List<Map<String, String>> shareTargets = const [],
}) => {
  'id': id,
  'version': '0.1.0',
  'authorized': authorized,
  'surface': {
    'nav': {'name': id, 'icon': id},
    'routes': routes,
    'open_with': openWith,
    'share_targets': shareTargets,
  },
  'bundle': bundleContract == null
      ? null
      : {
          'entry': '/ui/modules/$id/index.js',
          'css': <String>[],
          'contract': bundleContract,
          'runtime': 'shared',
          'windows': {'multi': true},
          'backgrounds': <Object?>[],
          'accepts': <String>[],
        },
  'content_reads': <String>[],
};

/// The household the fixture manifests are read for.
const fixtureHouseholdId =
    'stube:core:household:0190c1c2-0000-7000-8000-000000000002';

/// The account the fixture sessions belong to.
const fixtureAccountId =
    'stube:core:account:0190c1c2-0000-7000-8000-000000000001';

/// A manifest with [modules] and the server's web [contract] version.
Map<String, Object?> manifestJson(
  List<Map<String, Object?>> modules, {
  String contract = '1.1.0',
  String household = fixtureHouseholdId,
}) => {
  'build': 'b1',
  'contract': contract,
  'household': {'id': household, 'name': 'Synthetic home'},
  'modules': modules,
  'system_apps': <String>[],
};
