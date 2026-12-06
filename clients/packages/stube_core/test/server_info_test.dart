import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

void main() {
  test('parses the discovery document served at /.well-known/stube', () {
    final info = ServerInfo.fromJson({
      'name': 'stube',
      'version': '0.1.0',
      'public_url': 'https://home.example.org',
      'modules': [
        {
          'id': 'calendar',
          'version': '0.2.0',
          'api': '/api/calendar/v1',
          'protocols': ['caldav', 'webdav-sync'],
        },
      ],
      'links': {
        'openid-configuration':
            'https://home.example.org/.well-known/openid-configuration',
      },
    });

    expect(info.version, '0.1.0');
    expect(info.publicUrl, Uri.parse('https://home.example.org'));
    expect(info.hasModule('calendar'), isTrue);
    expect(info.hasModule('photos'), isFalse);
    final calendar = info.modules['calendar']!;
    expect(calendar.version, '0.2.0');
    expect(calendar.apiBase, '/api/calendar/v1');
    expect(calendar.protocols, ['caldav', 'webdav-sync']);
    expect(
      info.links['openid-configuration'],
      Uri.parse('https://home.example.org/.well-known/openid-configuration'),
    );
  });

  test('ignores unknown members', () {
    final info = ServerInfo.fromJson({
      'name': 'stube',
      'version': '0.3.0',
      'public_url': 'https://home.example.org',
      'experimental': {'anything': true},
      'mcp': {'endpoint': '/mcp'},
      'modules': [
        {
          'id': 'files',
          'version': '0.1.0',
          'api': '/api/files/v1',
          'protocols': [
            'webdav',
            {'name': 'future'},
          ],
          'surface': 'future',
        },
      ],
      'links': {
        'events': {'href': 'https://home.example.org/events'},
      },
    });

    expect(info.version, '0.3.0');
    expect(info.modules['files']!.apiBase, '/api/files/v1');
    expect(info.modules['files']!.protocols, ['webdav']);
    expect(info.links, isEmpty);
  });

  test('parses a document from an older server', () {
    final info = ServerInfo.fromJson({
      'name': 'stube',
      'version': '0.1.0',
      'modules': [
        {'id': 'files', 'version': '0.1.0'},
      ],
    });

    expect(info.publicUrl, isNull);
    expect(info.links, isEmpty);
    expect(info.modules['files']!.apiBase, '/api/files/v1');
    expect(info.modules['files']!.protocols, isEmpty);
  });
}
