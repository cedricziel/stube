import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

/// The Library's search screen (photos-online-search group 7).
///
/// It is pushed from the Library's Search action and holds nothing the person did not type: no
/// query, result or image outlives it. It sends nothing until a person submits a query.
class PhotosSearchScreen extends StatelessWidget {
  /// Creates the screen over [client], the account-bound search client of the active session.
  const PhotosSearchScreen({required this.client, super.key});

  /// What reads results for the active session; the screen sends nothing without a submit.
  final PhotosSearchClient client;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Scaffold(
      appBar: AppBar(title: const Text('Search')),
      body: SafeArea(
        child: Column(
          children: <Widget>[
            Padding(
              padding: EdgeInsets.all(tokens.space4),
              child: const TextField(
                textInputAction: TextInputAction.search,
                decoration: InputDecoration(
                  labelText: 'Search photos',
                  prefixIcon: StubeIcon('search'),
                ),
              ),
            ),
            const Expanded(
              child: StubeEmptyState(
                icon: 'search',
                title: 'Search your photos',
                description: 'Type a word and press Enter.',
              ),
            ),
          ],
        ),
      ),
    );
  }
}
