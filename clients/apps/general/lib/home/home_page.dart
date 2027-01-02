import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../day_watch.dart';
import '../device_zone.dart';
import '../texts/hub_texts.dart';
import 'home_parts.dart';
import 'home_today.dart';

/// One tile of Home: an app of the household, or Search.
@immutable
class HomeTile {
  /// Creates the tile [id], which [onTap] opens.
  const HomeTile({
    required this.id,
    required this.label,
    required this.icon,
    required this.onTap,
  });

  /// The module's id, or `search`; it picks the tile's colour.
  final String id;

  /// The name under the tile.
  final String label;

  /// The icon name from the shared set.
  final String icon;

  /// Opens what the tile stands for.
  final VoidCallback onTap;
}

/// The card of one album's news.
@immutable
class HomePhotos {
  /// Creates the card's content.
  const HomePhotos({
    required this.albumId,
    required this.title,
    required this.count,
    required this.changedAt,
    required this.news,
  });

  /// The album's global id.
  final String albumId;

  /// Its title.
  final String title;

  /// How many of its pictures are new.
  final int count;

  /// When it last changed.
  final DateTime changedAt;

  /// The pictures and who added them.
  final NewPhotos news;
}

/// Hub's first tab: the household on top, a greeting with the date, and the apps.
class HomePage extends StatefulWidget {
  /// Creates the page; [now] is read on each build, so the greeting follows the clock.
  const HomePage({
    required this.name,
    required this.now,
    required this.household,
    required this.actions,
    required this.tiles,
    required this.parts,
    required this.today,
    required this.todayApps,
    required this.openEvent,
    required this.openTask,
    required this.openApp,
    required this.photos,
    required this.openAlbum,
    required this.recent,
    required this.openFile,
    required this.stale,
    required this.onRetry,
    required this.onRefresh,
    required this.onNewDay,
    this.empty,
    super.key,
  });

  /// The person's name, empty when the server sent none.
  final String name;

  /// The clock.
  final DateTime Function() now;

  /// The household's name and its switcher.
  final Widget household;

  /// What sits at the end of the top line, such as the bell and the account.
  final List<Widget> actions;

  /// The apps of the household and Search.
  final List<HomeTile> tiles;

  /// Which of the parts below show, and in what order.
  final HomeParts parts;

  /// What is on today; null when that is nothing or not known.
  final ValueListenable<HomeToday?> today;

  /// The apps that know about it.
  final TodayApps todayApps;

  /// Opens an appointment or birthday.
  final ValueChanged<TodayEvent> openEvent;

  /// Opens the list of a task.
  final ValueChanged<TodayTask> openTask;

  /// Opens the app with this id.
  final ValueChanged<String> openApp;

  /// The newest photos the person has not seen; null hides the card.
  final ValueListenable<HomePhotos?> photos;

  /// Opens their album.
  final ValueChanged<HomePhotos> openAlbum;

  /// The files changed last; empty hides that part.
  final ValueListenable<List<RecentFile>> recent;

  /// Opens one of them.
  final ValueChanged<RecentFile> openFile;

  /// Whether something shown stayed although reading it again failed.
  final ValueListenable<bool> stale;

  /// Reads those parts again.
  final VoidCallback onRetry;

  /// Reads everything on Home again, for a pull; done when it was read.
  final Future<void> Function() onRefresh;

  /// Reads Today again, as the day changed while the page was open.
  final VoidCallback onNewDay;

  /// What to say when the household has no apps.
  final String? empty;

  @override
  State<HomePage> createState() => _HomePageState();
}

class _HomePageState extends State<HomePage> with DayWatch {
  /// The heading of Today, which the line under the date leads to.
  final _todayList = GlobalKey();

  @override
  DateTime clock() => widget.now();

  @override
  void newDay(DeviceZone? zone) {
    setState(() {});
    widget.onNewDay();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final page = widget;
    final at = page.now();
    final knowsToday =
        page.todayApps.calendar != null || page.todayApps.tasks != null;
    return Material(
      color: theme.colorScheme.surface,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Material(
            color: theme.colorScheme.surfaceContainerLow,
            child: SafeArea(
              bottom: false,
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: tokens.space4,
                  vertical: tokens.space2,
                ),
                child: Row(
                  children: <Widget>[
                    const StubeIcon('household'),
                    SizedBox(width: tokens.space2),
                    Expanded(child: page.household),
                    ...page.actions,
                  ],
                ),
              ),
            ),
          ),
          Expanded(
            child: RefreshIndicator(
              onRefresh: page.onRefresh,
              child: ListView(
                physics: const AlwaysScrollableScrollPhysics(),
                padding: EdgeInsets.all(tokens.space4),
                children: <Widget>[
                  StubeReadable(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: <Widget>[
                        Semantics(
                          header: true,
                          child: Text(
                            HubTexts.of(context).greeting(at.hour, page.name),
                            style: theme.textTheme.displaySmall,
                          ),
                        ),
                        SizedBox(height: tokens.space1),
                        Text(
                          MaterialLocalizations.of(context).formatFullDate(at),
                          style: theme.textTheme.labelMedium?.copyWith(
                            color: theme.colorScheme.onSurfaceVariant,
                          ),
                        ),
                        if (knowsToday)
                          ValueListenableBuilder(
                            valueListenable: page.today,
                            builder: (context, today, _) => TodayLine(
                              today: today,
                              apps: page.todayApps,
                              list: _todayList,
                            ),
                          )
                        else
                          SizedBox(height: tokens.space6),
                        ValueListenableBuilder(
                          valueListenable: page.stale,
                          builder: (context, stale, _) => stale
                              ? Padding(
                                  padding: EdgeInsets.only(
                                    bottom: tokens.space4,
                                  ),
                                  child: StubeStaleNotice(
                                    onRetry: page.onRetry,
                                  ),
                                )
                              : const SizedBox.shrink(),
                        ),
                        if (page.empty case final empty?) ...<Widget>[
                          Text(empty, style: theme.textTheme.bodyMedium),
                          SizedBox(height: tokens.space4),
                        ],
                        _Tiles(page.tiles),
                        ListenableBuilder(
                          listenable: Listenable.merge([
                            page.parts,
                            page.today,
                            page.photos,
                            page.recent,
                          ]),
                          builder: (context, _) => Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: <Widget>[
                              for (final part in page.parts.shown)
                                _part(part, at) ?? const SizedBox.shrink(),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget? _part(HomePart part, DateTime at) => switch (part) {
    HomePart.today => switch (widget.today.value) {
      final today? => TodayList(
        today: today,
        apps: widget.todayApps,
        heading: _todayList,
        openEvent: widget.openEvent,
        openTask: widget.openTask,
        openApp: widget.openApp,
      ),
      _ => null,
    },
    HomePart.photos => switch (widget.photos.value) {
      final news? => _NewPhotosCard(news, now: at, open: widget.openAlbum),
      _ => null,
    },
    HomePart.files => switch (widget.recent.value) {
      [] => null,
      final files => _PickUp(files, now: at, open: widget.openFile),
    },
  };
}

/// How long ago; the date for one a week old or, by a wrong clock, still to come.
String _age(BuildContext context, DateTime at, DateTime now) {
  final says = HubTexts.of(context);
  final gap = now.difference(at);
  if (!gap.isNegative && gap < const Duration(days: 7)) return says.ago(gap);
  final date = MaterialLocalizations.of(context).formatMediumDate(at);
  return at.year == now.year ? date : says.dateIn(date, at.year);
}

class _PickUp extends StatelessWidget {
  const _PickUp(this.files, {required this.now, required this.open});

  final List<RecentFile> files;
  final DateTime now;
  final ValueChanged<RecentFile> open;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        SizedBox(height: tokens.space6),
        Semantics(
          header: true,
          child: Text(
            HubTexts.of(context).recentFiles,
            style: theme.textTheme.titleMedium,
          ),
        ),
        for (final file in files)
          ListTile(
            contentPadding: EdgeInsets.zero,
            leading: StubeIcon(file.icon),
            title: Text(
              file.name,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
            ),
            subtitle: Text(
              [
                HubTexts.of(context)
                    .changed(_age(context, file.changedAt, now)),
                ?switch (file) {
                  RecentFile(inOwnFiles: true) => HubTexts.of(context).ownFiles,
                  RecentFile(inSharedSpace: true) => HubTexts.of(
                    context,
                  ).filesOf(file.spaceOwner),
                  _ => file.folder,
                },
              ].join(' \u00b7 '),
            ),
            onTap: () => open(file),
          ),
      ],
    );
  }
}

/// Up to five pictures, the first one large, what they are, and the way to the album.
class _NewPhotosCard extends StatelessWidget {
  const _NewPhotosCard(this.photos, {required this.now, required this.open});

  final HomePhotos photos;
  final DateTime now;
  final ValueChanged<HomePhotos> open;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final pictures = photos.news.pictures;
    final more = photos.count - pictures.length;
    final from = photos.news.from;
    Widget cell(int index) => Expanded(
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          Image.memory(
            pictures[index],
            fit: BoxFit.cover,
            gaplessPlayback: true,
            excludeFromSemantics: true,
            errorBuilder: (_, _, _) =>
                ColoredBox(color: theme.colorScheme.surfaceContainerHighest),
          ),
          if (index == pictures.length - 1 && more > 0)
            ColoredBox(
              color: theme.colorScheme.scrim,
              child: Center(
                child: Text(
                  '+$more',
                  style: theme.textTheme.titleMedium?.copyWith(
                    color: Color(tokens.colors.onMedia),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
    Widget line(Axis axis, List<Widget> parts) => Flex(
      direction: axis,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        for (final (i, part) in parts.indexed) ...<Widget>[
          if (i > 0) SizedBox.square(dimension: tokens.space1),
          part,
        ],
      ],
    );
    // The rows beside the large picture, chosen so that no place stays empty.
    final beside = switch (pictures.length) {
      1 => const <List<int>>[],
      2 => const <List<int>>[
        [1],
      ],
      3 => const <List<int>>[
        [1],
        [2],
      ],
      4 => const <List<int>>[
        [1],
        [2, 3],
      ],
      _ => const <List<int>>[
        [1, 2],
        [3, 4],
      ],
    };
    return Padding(
      key: const ValueKey('home-new-photos'),
      padding: EdgeInsets.only(top: tokens.space6),
      child: Card(
        margin: EdgeInsets.zero,
        clipBehavior: Clip.antiAlias,
        child: Padding(
          padding: EdgeInsets.all(tokens.space3),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              Semantics(
                header: true,
                child: Text(
                  HubTexts.of(context).newPhotos(from),
                  style: theme.textTheme.titleMedium,
                ),
              ),
              SizedBox(height: tokens.space2),
              AspectRatio(
                aspectRatio: 2,
                child: line(Axis.horizontal, <Widget>[
                  cell(0),
                  if (beside.isNotEmpty)
                    Expanded(
                      child: line(Axis.vertical, <Widget>[
                        for (final row in beside)
                          Expanded(
                            child: line(Axis.horizontal, <Widget>[
                              for (final index in row) cell(index),
                            ]),
                          ),
                      ]),
                    ),
                ]),
              ),
              SizedBox(height: tokens.space2),
              Text(
                '${HubTexts.of(context).newIn(photos.count, photos.title)} \u00b7 '
                '${_age(context, photos.changedAt, now)}',
              ),
              SizedBox(height: tokens.space2),
              Align(
                alignment: AlignmentDirectional.centerStart,
                child: FilledButton.tonal(
                  onPressed: () => open(photos),
                  style: touchTarget(),
                  child: Text(HubTexts.of(context).openAlbum),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Tiles extends StatelessWidget {
  const _Tiles(this.tiles);

  final List<HomeTile> tiles;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    // Four to a row, fewer where large text would not fit under a tile.
    final room = MediaQuery.textScalerOf(context).scale(tokens.space16 + 8);
    return LayoutBuilder(
      builder: (context, bounds) {
        final perRow = (bounds.maxWidth / room).floor().clamp(2, 4);
        return Wrap(
          runSpacing: tokens.space4,
          children: <Widget>[
            for (final tile in tiles)
              SizedBox(
                width: (bounds.maxWidth / perRow).floorToDouble(),
                child: _Tile(tile),
              ),
          ],
        );
      },
    );
  }
}

/// The colour the web gives the app [id] (`web/shell/src/apps/colour.ts`), so it looks the
/// same in both. An app without one of its own keeps a spare colour, picked by its name.
int _appColour(String id, StubeTokens tokens) {
  final colors = tokens.colors;
  return switch (id) {
    'files' => colors.appFiles,
    'photos' => colors.appPhotos,
    'music' => colors.appMusic,
    'tasks' => colors.appTasks,
    'calendar' => colors.appCalendar,
    'contacts' => colors.appContacts,
    'notes' => colors.appNotes,
    'search' => colors.appSearch,
    'settings' || 'admin' => colors.appSettings,
    _ => [
      colors.appFiles,
      colors.appPhotos,
      colors.appMusic,
      colors.appSearch,
      colors.appTasks,
    ][id.runes.fold(0, (sum, rune) => sum + rune) % 5],
  };
}

class _Tile extends StatelessWidget {
  const _Tile(this.tile);

  final HomeTile tile;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final colors = tokens.colors;
    final color = _appColour(tile.id, tokens);
    final corner = BorderRadius.circular(tokens.radiusLg + tokens.radiusXs);
    return MergeSemantics(
      key: ValueKey('home-tile-${tile.id}'),
      child: Semantics(
        button: true,
        child: InkWell(
          onTap: tile.onTap,
          borderRadius: corner,
          child: Column(
            children: <Widget>[
              Container(
                width: tokens.space12 + tokens.space3,
                height: tokens.space12 + tokens.space3,
                decoration: BoxDecoration(
                  color: Color(color),
                  borderRadius: corner,
                ),
                alignment: Alignment.center,
                child: StubeIcon(
                  tile.icon,
                  size: tokens.iconLg + tokens.space1,
                  color: Color(colors.onMedia),
                ),
              ),
              SizedBox(height: tokens.space1),
              Text(
                tile.label,
                maxLines: 2,
                textAlign: TextAlign.center,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.labelMedium,
              ),
            ],
          ),
        ),
      ),
    );
  }
}
