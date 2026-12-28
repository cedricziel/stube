import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:stube_api/stube_api.dart';
import 'package:test/test.dart';

void main() {
  test('a query value that is a list repeats its parameter', () async {
    late Uri asked;
    final client = StubeClient(
      baseUrl: Uri.parse('https://stube.example'),
      httpClient: MockClient((request) async {
        asked = request.url;
        return http.Response('{}', 200);
      }),
    );

    await client.get<void>(
      '/api/v1/search',
      query: {
        'type': 'files/file',
        'facet.media': ['application', 'text'],
        'cursor': null,
      },
    );

    expect(asked.queryParametersAll['facet.media'], ['application', 'text']);
    expect(asked.queryParameters['type'], 'files/file');
    expect(asked.queryParameters.containsKey('cursor'), isFalse);
  });
}
