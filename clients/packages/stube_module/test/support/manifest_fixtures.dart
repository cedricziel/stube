/// A manifest module entry as `GET /api/v1/ui/manifest` serves it.
Map<String, Object?> manifestModule(
  String id, {
  String? bundleContract = '^1',
  bool authorized = true,
  List<Map<String, String>> openWith = const [],
  List<String> routes = const [],
}) => {
  'id': id,
  'version': '0.1.0',
  'authorized': authorized,
  'surface': {
    'nav': {'name': id, 'icon': id},
    'routes': routes,
    'open_with': openWith,
    'share_targets': <Object?>[],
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

/// A manifest with [modules] and the server's web [contract] version.
Map<String, Object?> manifestJson(
  List<Map<String, Object?>> modules, {
  String contract = '1.1.0',
}) => {
  'build': 'b1',
  'contract': contract,
  'modules': modules,
  'system_apps': <String>[],
};
