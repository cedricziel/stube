import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

/// Photos' two destinations, Library first, with the Account avatar on the bar.
///
/// [StubeScaffold] builds only the current page, so each slot sits in its own
/// [PageStorage] bucket: scrollables inside it restore their offset when the
/// person comes back.
class PhotosLibraryNavigation extends StatefulWidget {
  /// Creates the navigation around the [library] and [albums] slots.
  const PhotosLibraryNavigation({
    required this.library,
    required this.albums,
    required this.accountName,
    required this.onAccount,
    super.key,
  });

  /// The Library destination, shown first.
  final Widget library;

  /// The existing Albums content.
  final Widget albums;

  /// The account's name, for the avatar's letter and accessible label.
  final String accountName;

  /// Opens the existing account-selection surface.
  final VoidCallback onAccount;

  @override
  State<PhotosLibraryNavigation> createState() =>
      _PhotosLibraryNavigationState();
}

class _PhotosLibraryNavigationState extends State<PhotosLibraryNavigation> {
  final _libraryBucket = PageStorageBucket();
  final _albumsBucket = PageStorageBucket();
  int _current = 0;

  Widget _slot(PageStorageBucket bucket, String key, Widget child) =>
      PageStorage(
        bucket: bucket,
        child: KeyedSubtree(key: PageStorageKey<String>(key), child: child),
      );

  @override
  Widget build(BuildContext context) => StubeScaffold(
    current: _current,
    onSelected: (index) => setState(() => _current = index),
    destinations: <StubeDestination>[
      StubeDestination(
        label: 'Library',
        icon: 'photos',
        page: _slot(_libraryBucket, 'photos-library', widget.library),
      ),
      StubeDestination(
        label: 'Albums',
        icon: 'folder',
        page: _slot(_albumsBucket, 'photos-albums', widget.albums),
      ),
    ],
    actions: <Widget>[
      _AccountAvatar(name: widget.accountName, onPressed: widget.onAccount),
    ],
  );
}

class _AccountAvatar extends StatelessWidget {
  const _AccountAvatar({required this.name, required this.onPressed});

  final String name;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final trimmed = name.trim();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    return IconButton(
      tooltip: 'Account',
      onPressed: onPressed,
      icon: Semantics(
        label: trimmed.isEmpty ? 'Account' : 'Account, $trimmed',
        excludeSemantics: true,
        child: CircleAvatar(
          backgroundColor: scheme.primaryContainer,
          foregroundColor: scheme.onPrimaryContainer,
          child: trimmed.isEmpty
              ? const StubeIcon('user')
              : Text(
                  trimmed.characters.first.toUpperCase(),
                  style: style.labelLarge,
                ),
        ),
      ),
    );
  }
}
