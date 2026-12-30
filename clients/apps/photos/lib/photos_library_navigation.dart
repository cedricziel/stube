import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:material_ui/material_ui.dart';
import 'package:stube_photos/stube_photos.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup_pill.dart';
import 'texts/photos_texts.dart';

/// Photos' two destinations, Library first, with the Account avatar on the bar
/// and the Library title beside it.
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
    this.backupPill,
    this.onLibraryReturned,
    this.onLibraryWillHide,
    this.notice,
    this.aboveNavigation,
    this.searchOffered,
    this.onSearch,
    this.onFindAlbum,
    this.newAlbum,
    this.newAlbums,
    this.libraryRequests,
    super.key,
  });

  /// The Library destination, shown first.
  final Widget library;

  /// The existing Albums content.
  final Widget albums;

  /// The account's name, for the avatar's letter and accessible label.
  final String accountName;

  /// Opens the existing account-selection surface.
  /// Opens the account menu; null while it cannot open (the screen is saving a switch), so the
  /// button shows as off instead of taking a tap that does nothing.
  final VoidCallback? onAccount;

  /// The state of the backup, in the Library's header.
  final Widget? backupPill;

  /// Runs only when the person switches from Albums back to Library.
  final VoidCallback? onLibraryReturned;

  /// Invalidates Library requests before a retained Albums destination is
  /// shown, without waiting for inherited visibility dependencies.
  final VoidCallback? onLibraryWillHide;

  /// One account-scoped AppRoot notice, announced once as a live region.
  final String? notice;

  /// What sits above the navigation, on every destination (the running shares' tray); null for
  /// nothing.
  final Widget? aboveNavigation;

  /// Whether the Library offers Search now. Null offers none.
  final ValueListenable<bool>? searchOffered;

  /// Opens the search screen; the Search action calls it.
  final void Function({required bool focusQuery})? onSearch;

  /// Focuses the album filter when the person presses Find on Albums.
  final VoidCallback? onFindAlbum;

  /// What the Albums list offers for **New album**, drawn in the bar.
  final PhotosNewAlbumAction? newAlbum;

  /// How many albums have something new, on the Albums destination.
  final ValueListenable<int>? newAlbums;

  /// Shows the Library each time it changes, as when the person goes back from the album list.
  final Listenable? libraryRequests;

  @override
  State<PhotosLibraryNavigation> createState() =>
      _PhotosLibraryNavigationState();
}

class _PhotosLibraryNavigationState extends State<PhotosLibraryNavigation> {
  final _libraryBucket = PageStorageBucket();
  final _albumsBucket = PageStorageBucket();
  final _libraryController = ScrollController();
  final _albumsController = ScrollController();
  final _libraryVisibility = ValueNotifier(true);
  final _libraryReselected = ValueNotifier(0);
  final _monthTitle = PhotosLibraryMonthName();
  int _current = 0;

  /// Whether a page opened from the album list draws the bar.
  bool _albumBar = false;

  @override
  void initState() {
    super.initState();
    widget.searchOffered?.addListener(_offerChanged);
    _monthTitle.goToMonth.addListener(_offerChanged);
    widget.libraryRequests?.addListener(_showLibrary);
  }

  void _showLibrary() {
    if (_current != 0) _selectDestination(0);
  }

  @override
  void didUpdateWidget(PhotosLibraryNavigation oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.searchOffered != widget.searchOffered) {
      oldWidget.searchOffered?.removeListener(_offerChanged);
      widget.searchOffered?.addListener(_offerChanged);
    }
    if (oldWidget.libraryRequests != widget.libraryRequests) {
      oldWidget.libraryRequests?.removeListener(_showLibrary);
      widget.libraryRequests?.addListener(_showLibrary);
    }
  }

  void _offerChanged() {
    if (mounted) setState(() {});
  }

  bool get _searchOffered =>
      widget.onSearch != null && (widget.searchOffered?.value ?? false);

  /// Search's place in the bar: it opens over the page rather than becoming it.
  static const _searchIndex = 2;

  void _selectDestination(int index) {
    if (index == _searchIndex) {
      if (_searchOffered) widget.onSearch!(focusQuery: false);
      return;
    }
    if (index == _current) {
      if (index == 0) _libraryReselected.value++;
      return;
    }
    _libraryVisibility.value = index == 0;
    if (_current == 0 && index == 1) widget.onLibraryWillHide?.call();
    final returningToLibrary = _current == 1 && index == 0;
    setState(() => _current = index);
    if (returningToLibrary) widget.onLibraryReturned?.call();
  }

  Widget _slot(PageStorageBucket bucket, String key, Widget child) =>
      PageStorage(
        bucket: bucket,
        child: KeyedSubtree(key: PageStorageKey<String>(key), child: child),
      );

  @override
  void dispose() {
    widget.searchOffered?.removeListener(_offerChanged);
    widget.libraryRequests?.removeListener(_showLibrary);
    _libraryVisibility.dispose();
    _libraryReselected.dispose();
    _monthTitle.dispose();
    _libraryController.dispose();
    _albumsController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _screen));

  Widget _screen(BuildContext context) {
    final says = PhotosTexts.ofScreen(context);
    final pages = <Widget>[
      _slot(
        _libraryBucket,
        'photos-library',
        PrimaryScrollController(
          controller: _libraryController,
          child: PhotosLibraryVisibility(
            visible: _current == 0,
            visibility: _libraryVisibility,
            reselected: _libraryReselected,
            child: PhotosLibraryMonthTitle(
              title: _monthTitle,
              child: widget.library,
            ),
          ),
        ),
      ),
      _slot(
        _albumsBucket,
        'photos-albums',
        PrimaryScrollController(
          controller: _albumsController,
          child: NotificationListener<StubePageBarNotification>(
            onNotification: (notice) {
              setState(() => _albumBar = notice.covers);
              return true;
            },
            // The albums are not translated yet.
            child: StubeUntranslated(child: widget.albums),
          ),
        ),
      ),
    ];
    final showBar = _current == 0 || !_albumBar;
    final line = BackupPill.takesALine(context);
    final retainedPages = _RetainedPages(
      backupLine: switch (widget.backupPill) {
        final pill? when line && showBar => BackupPillLine(child: pill),
        _ => null,
      },
      current: _current,
      pages: pages,
      notice: widget.notice,
    );
    final screen = PrimaryScrollController(
      controller: _current == 0 ? _libraryController : _albumsController,
      child: StubeScaffold(
        current: _current,
        onSelected: _selectDestination,
        aboveNavigation: widget.aboveNavigation,
        showBar: showBar,
        destinations: <StubeDestination>[
          StubeDestination(
            label: says.library,
            title: says.library,
            subtitle: _monthTitle,
            largeTitle: true,
            icon: 'photos',
            page: retainedPages,
          ),
          StubeDestination(
            label: says.albums,
            title: says.albums,
            icon: 'album',
            newCount: widget.newAlbums,
            page: retainedPages,
          ),
          if (_searchOffered)
            StubeDestination(
              label: says.search,
              icon: 'search',
              page: retainedPages,
            ),
        ],
        actions: <Widget>[
          if (!line) ?widget.backupPill,
          if (_current == 0 && _monthTitle.goToMonth.value != null)
            PhotosLibraryGoToMonthAction(title: _monthTitle),
          if (_current == 1)
            if (widget.newAlbum case final action?)
              _NewAlbumButton(action: action),
          _AccountAvatar(name: widget.accountName, onPressed: widget.onAccount),
        ],
      ),
    );
    return photoFindShortcuts(
      onFind: _current == 0 && _searchOffered
          ? () {
              if (_current == 0 &&
                  _searchOffered &&
                  ModalRoute.isCurrentOf(context) != false) {
                widget.onSearch!(focusQuery: true);
              }
            }
          : _current == 1
          ? widget.onFindAlbum
          : null,
      child: screen,
    );
  }
}

/// A round plus on a phone; where there is room, the words as well.
class _NewAlbumButton extends StatelessWidget {
  const _NewAlbumButton({required this.action});

  final PhotosNewAlbumAction action;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: action,
    builder: (context, _) {
      if (!action.offered) return const SizedBox.shrink();
      final tokens = Theme.of(context).extension<StubeTokens>()!;
      // Keeps the button clear of the backup pill beside it.
      return Padding(
        padding: EdgeInsetsDirectional.only(start: tokens.space2),
        child: _button(context),
      );
    },
  );

  Widget _button(BuildContext context) {
    final onPressed = action.onPressed == null
        ? null
        : () => action.onPressed?.call();
    if (MediaQuery.sizeOf(context).width < StubeScaffold.railBreakpoint) {
      final scheme = Theme.of(context).colorScheme;
      return IconButton.filled(
        focusNode: action.focusNode,
        tooltip: PhotosTexts.ofScreen(context).newAlbum,
        onPressed: onPressed,
        // The bar's icon colour would otherwise sit on the filled circle.
        icon: Icon(
          Icons.add,
          color: onPressed == null ? null : scheme.onPrimary,
        ),
      );
    }
    return FilledButton.icon(
      focusNode: action.focusNode,
      onPressed: onPressed,
      icon: const Icon(Icons.add),
      label: Text(PhotosTexts.ofScreen(context).newAlbum),
    );
  }
}

class _RetainedPages extends StatelessWidget {
  const _RetainedPages({
    required this.current,
    required this.pages,
    required this.notice,
    required this.backupLine,
  }) : super(key: const ValueKey<String>('photos-retained-destinations'));

  final int current;
  final List<Widget> pages;
  final String? notice;

  /// The backup's state where the bar has no room for it.
  final Widget? backupLine;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return Column(
      children: <Widget>[
        ?backupLine,
        if (notice case final text?)
          SafeArea(
            bottom: false,
            child: Padding(
              padding: EdgeInsets.fromLTRB(
                tokens.space4,
                tokens.space2,
                tokens.space4,
                tokens.space2,
              ),
              child: Semantics(
                liveRegion: true,
                child: Align(
                  alignment: AlignmentDirectional.centerStart,
                  child: Text(
                    text,
                    style: Theme.of(context).textTheme.bodyMedium,
                  ),
                ),
              ),
            ),
          ),
        Expanded(
          child: MediaQuery.removePadding(
            context: context,
            // The notice already keeps clear of the status bar.
            removeTop: notice != null,
            child: IndexedStack(
              index: current,
              children: <Widget>[
                for (final (index, page) in pages.indexed)
                  TickerMode(
                    key: ValueKey<String>('photos-destination-ticker-$index'),
                    enabled: index == current,
                    child: ExcludeFocus(
                      key: ValueKey<String>('photos-destination-focus-$index'),
                      excluding: index != current,
                      child: ExcludeSemantics(
                        key: ValueKey<String>(
                          'photos-destination-semantics-$index',
                        ),
                        excluding: index != current,
                        child: IgnorePointer(
                          key: ValueKey<String>(
                            'photos-destination-pointer-$index',
                          ),
                          ignoring: index != current,
                          child: page,
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

class _AccountAvatar extends StatelessWidget {
  const _AccountAvatar({required this.name, required this.onPressed});

  final String name;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final trimmed = name.trim();
    final says = PhotosTexts.ofScreen(context);
    return IconButton(
      tooltip: says.account,
      onPressed: onPressed,
      icon: Semantics(
        label: trimmed.isEmpty ? says.account : says.accountOf(trimmed),
        excludeSemantics: true,
        child: PhotosAccountCircle(name: trimmed),
      ),
    );
  }
}

/// The circle that stands for an account: the first letter of its name.
class PhotosAccountCircle extends StatelessWidget {
  /// Creates the circle for [name].
  const PhotosAccountCircle({required this.name, this.radius, super.key});

  /// The account's name; empty shows a person.
  final String name;

  /// The circle's radius; null is the default size.
  final double? radius;

  @override
  Widget build(BuildContext context) {
    final trimmed = name.trim();
    final scheme = Theme.of(context).colorScheme;
    final style = Theme.of(context).textTheme;
    return CircleAvatar(
      radius: radius,
      backgroundColor: scheme.primaryContainer,
      foregroundColor: scheme.onPrimaryContainer,
      child: trimmed.isEmpty
          ? const StubeIcon('user')
          : Text(
              trimmed.characters.first.toUpperCase(),
              style: style.labelLarge,
            ),
    );
  }
}
