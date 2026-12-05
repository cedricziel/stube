import 'package:stube_core/stube_core.dart';
import 'package:test/test.dart';

void main() {
  test('parses the discovery document served at /.well-known/stube', () {
    final info = ServerInfo.fromJson({
      'name': 'stube',
      'version': '0.1.0',
      'modules': [
        {'id': 'files', 'version': '0.1.0'},
      ],
    });

    expect(info.version, '0.1.0');
    expect(info.hasModule('files'), isTrue);
    expect(info.hasModule('photos'), isFalse);
  });
}
