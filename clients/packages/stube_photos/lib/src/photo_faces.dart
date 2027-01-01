import 'dart:async';
import 'dart:math';

import 'package:flutter/foundation.dart' show ValueListenable;
import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'person_face.dart';
import 'photos_library_thumbnail_loader.dart';
import 'photos_linked_person.dart';
import 'photos_send_copy.dart';
import 'texts/people_words.dart';
import 'who_is_this_dialog.dart';

/// Counts the corrections made from photos, so that pages of people below them read again.
final peopleCorrected = ValueNotifier<int>(0);

/// The faces in the photo that a viewer shows, and what a person does with them.
///
/// Without an answer there are none: nobody asked for them, so a failure is not shown.
class PhotoFaces extends ChangeNotifier {
  /// Creates the faces of one viewer.
  PhotoFaces({
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.onSignInAgain,
    this.copies,
    this.now,
  });

  /// The account that looks.
  final AccountSession session;

  /// The transport of the viewer, which may have none.
  final http.Client Function() httpClient;

  /// Whether the viewer still shows the photo to this account.
  final bool Function() isCurrent;

  /// Called when the server refuses the account for something the person asked for.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Asks the person to sign in again from the photos of somebody.
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// Sends and saves copies of the photos of somebody.
  final PhotosSendCopyService? copies;

  /// Where the time is read.
  final DateTime Function()? now;

  /// The faces in the photo, from left to right.
  List<PhotosAssetFace> get items => _items;
  List<PhotosAssetFace> _items = const [];

  /// Whether all frames show.
  bool get shown => _shown;
  bool _shown = false;
  set shown(bool value) {
    _shown = value;
    notifyListeners();
  }

  /// Whether the household lets Stube recognise faces and the account may see them; null until
  /// the server said so.
  bool? _on;
  Object _look = Object();
  ModalRoute<Object?>? _question;
  Route<void>? _person;
  bool _disposed = false;

  /// Reads the pictures of the faces.
  late final PhotosLibraryThumbnailLoader pictures = _madePictures =
      personFaceLoader(
        session: session,
        httpClient: httpClient(),
        isCurrent: () => !_disposed && isCurrent(),
        now: now,
      );
  PhotosLibraryThumbnailLoader? _madePictures;

  PhotosPeopleClient _client(
    bool Function() current, {
    Future<void> Function(AccountSession session)? refused,
  }) => PhotosPeopleClient(
    session: session,
    httpClient: httpClient(),
    isCurrent: current,
    onAuthenticationFailure: refused ?? (_) async {},
  );

  /// Reads the faces in the photo with the global id [asset]; those of another photo are gone
  /// at once.
  Future<void> read(String asset) async {
    final look = _look = Object();
    bool current() => !_disposed && identical(look, _look) && isCurrent();
    if (_on == false) return;
    try {
      final people = _client(current);
      _on ??= (await people.recognition())?.faces?.enabled ?? false;
      if (_on != true || !current()) return;
      final found = (await people.facesIn(asset)).items;
      if (!current()) return;
      _items = found;
      notifyListeners();
    } on Object catch (error) {
      if (error is StubeProblem && error.status == 403) _on = false;
      debugPrint('Could not read the faces: ${error.runtimeType}');
    }
  }

  /// Forgets the photo and closes what was opened from its faces.
  void leave() {
    _look = Object();
    _items = const [];
    final open = [?_question, ?_person];
    _question = null;
    _person = null;
    if (open.isEmpty) return;
    // This can be called while the tree is built, so the routes leave after the frame.
    WidgetsBinding.instance
      ..addPostFrameCallback((_) {
        for (final route in open) {
          if (route.isActive) route.navigator?.removeRoute(route);
        }
      })
      ..ensureVisualUpdate();
  }

  @override
  void dispose() {
    _disposed = true;
    leave();
    _madePictures?.dispose();
    super.dispose();
  }

  /// Asks who [face] in the photo [asset] is, above the page of [context].
  Future<void> ask(
    BuildContext context,
    String asset,
    PhotosAssetFace face,
  ) async {
    if (_question != null || _person != null || !isCurrent()) return;
    final look = _look;
    bool current() => !_disposed && identical(look, _look) && isCurrent();
    var stale = false;
    var open = true;
    final answer = await showStubeDialog<WhoAnswer>(
      context: context,
      builder: (dialog) {
        // Built again while it closes, which must not hold the next one back.
        if (open) _question = ModalRoute.of(dialog);
        return WhoIsThisDialog(
          face: face,
          client: _client(current, refused: onAuthenticationFailure),
          pictures: pictures,
          onStale: () => stale = true,
        );
      },
    );
    open = false;
    // Also without an answer: it may have been done.
    if (stale) peopleCorrected.value++;
    if (!current()) return;
    _question = null;
    if (stale) unawaited(read(asset));
    if (answer == null || !context.mounted) return;
    if (answer.said case final said?) {
      showStubeToast(
        ScaffoldMessenger.of(context),
        said(PeopleWords.of(context)),
        says: StubeTexts.of(context),
      );
    } else if (face.person case final person?) {
      await _show(context, asset, person.id);
    }
  }

  /// Opens the photos of [person], and reads the faces again on the way back.
  Future<void> _show(BuildContext context, String asset, String person) async {
    final look = _look;
    bool current() => !_disposed && identical(look, _look) && isCurrent();
    var changed = false;
    final route = _person = MaterialPageRoute<void>(
      builder: (_) => PhotosLinkedPerson(
        id: person,
        session: session,
        httpClient: httpClient(),
        isCurrent: current,
        onAuthenticationFailure: onAuthenticationFailure,
        onSignInAgain: onSignInAgain,
        copies: copies,
        onChanged: () => changed = true,
      ),
    );
    await Navigator.of(context).push(route);
    if (changed) peopleCorrected.value++;
    if (!current()) return;
    _person = null;
    await read(asset);
  }
}

/// A frame around each face of the photo behind it, which fills the same box. A frame shows
/// under the mouse, or all of them with [shown].
class FaceFrames extends StatefulWidget {
  /// Creates the frames around [faces].
  const FaceFrames({
    required this.faces,
    required this.zoom,
    required this.shown,
    required this.onPick,
    super.key,
  });

  /// The faces, from left to right.
  final List<PhotosAssetFace> faces;

  /// How much the photo is enlarged, and around which point.
  final ValueListenable<({double scale, Alignment pivot})> zoom;

  /// Shows every frame, also to touch and the keyboard.
  final bool shown;

  /// Called with the face whose frame was pressed.
  final ValueChanged<PhotosAssetFace> onPick;

  @override
  State<FaceFrames> createState() => _FaceFramesState();
}

class _FaceFramesState extends State<FaceFrames> {
  String? _pointed;
  String? _focused;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) => ListenableBuilder(
      listenable: widget.zoom,
      builder: (context, _) => _frames(context, constraints.biggest),
    ),
  );

  Widget _frames(BuildContext context, Size size) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final zoom = widget.zoom.value;
    final pivot = zoom.pivot.alongSize(size);
    final photo = Offset.zero & size;
    final faces = [
      for (final (at, face) in widget.faces.indexed)
        (
          at: at,
          face: face,
          place: Rect.fromPoints(
            pivot +
                (Offset(face.box.x * size.width, face.box.y * size.height) -
                        pivot) *
                    zoom.scale,
            pivot +
                (Offset(
                          (face.box.x + face.box.width) * size.width,
                          (face.box.y + face.box.height) * size.height,
                        ) -
                        pivot) *
                    zoom.scale,
          ),
        ),
    ].where((face) => face.place.overlaps(photo)).toList();
    // A small face in front of a large one stays within reach.
    final inOrder = [...faces]
      ..sort(
        (a, b) => (b.place.width * b.place.height).compareTo(
          a.place.width * a.place.height,
        ),
      );
    bool shows(PhotosAssetFace face) => widget.shown || _pointed == face.id;
    return Stack(
      children: [
        for (final (:at, :face, :place) in inOrder)
          Positioned.fromRect(
            key: ValueKey(face.id),
            rect: Rect.fromCenter(
              center: place.center,
              width: max(place.width, tokens.touchTarget),
              height: max(place.height, tokens.touchTarget),
            ),
            child: MouseRegion(
              onEnter: (_) => setState(() => _pointed = face.id),
              onExit: (_) {
                if (_pointed == face.id) setState(() => _pointed = null);
              },
              child: shows(face) ? _frame(tokens, at, face, place.size) : null,
            ),
          ),
        for (final (at: _, :face, :place) in inOrder)
          if (shows(face)) _name(context, tokens, face, place, size),
      ],
    );
  }

  Widget _frame(StubeTokens tokens, int at, PhotosAssetFace face, Size size) {
    final scheme = Theme.of(context).colorScheme;
    final line = tokens.space1 / 2;
    return Semantics(
      container: true,
      button: true,
      label: face.person?.name ?? PeopleWords.of(context).facePlace(at + 1),
      child: InkWell(
        overlayColor: WidgetStatePropertyAll(
          scheme.surface.withValues(alpha: 0),
        ),
        splashFactory: NoSplash.splashFactory,
        onTap: () => widget.onPick(face),
        onFocusChange: (focused) => setState(
          () => focused
              ? _focused = face.id
              : _focused == face.id
              ? _focused = null
              : null,
        ),
        child: Center(
          child: SizedBox.fromSize(
            size: size,
            // Light inside dark, to be seen on any photo.
            child: DecoratedBox(
              decoration: BoxDecoration(
                border: Border.all(
                  color: _focused == face.id
                      ? Color(tokens.colors.focus)
                      : scheme.onSurface,
                  width: _focused == face.id ? line * 2 : line / 2,
                  strokeAlign: BorderSide.strokeAlignOutside,
                ),
                borderRadius: BorderRadius.circular(tokens.radiusSm),
              ),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  border: Border.all(color: scheme.surface, width: line),
                  borderRadius: BorderRadius.circular(tokens.radiusSm),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// The name below the frame, or above it where the photo ends.
  Widget _name(
    BuildContext context,
    StubeTokens tokens,
    PhotosAssetFace face,
    Rect place,
    Size size,
  ) {
    final theme = Theme.of(context);
    final style = theme.textTheme.labelLarge!;
    final scaler = MediaQuery.textScalerOf(context);
    final height =
        scaler.scale(style.fontSize!) * (style.height ?? 1.4) +
        2 * tokens.space1;
    final below = place.bottom + tokens.space1;
    final above = place.top - tokens.space1 - height;
    final top = below + height <= size.height
        ? below
        : above >= 0
        ? above
        : max(0.0, size.height - height);
    final width = min(size.width, scaler.scale(tokens.touchTarget * 4));
    final left = (place.center.dx - width / 2).clamp(0.0, size.width - width);
    return Positioned(
      left: left,
      top: top,
      width: width,
      height: height,
      child: IgnorePointer(
        child: ExcludeSemantics(
          child: Align(
            alignment: Alignment(
              ((place.center.dx - left) / width * 2 - 1).clamp(-1.0, 1.0),
              0,
            ),
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: theme.colorScheme.surface,
                borderRadius: BorderRadius.circular(tokens.radiusSm),
              ),
              child: Padding(
                padding: EdgeInsets.symmetric(
                  horizontal: tokens.space2,
                  vertical: tokens.space1,
                ),
                child: Text(
                  face.person?.name ??
                      (widget.shown ? '?' : PeopleWords.of(context).unnamed),
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: style,
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Who is in a photo, for its details.
class FaceList extends StatelessWidget {
  /// Lists [faces].
  const FaceList({
    required this.faces,
    required this.pictures,
    required this.onPick,
    super.key,
  });

  /// The faces, from left to right.
  final List<PhotosAssetFace> faces;

  /// Reads their pictures.
  final PhotosLibraryThumbnailLoader pictures;

  /// Called with the face whose row was pressed.
  final ValueChanged<PhotosAssetFace> onPick;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tokens = theme.extension<StubeTokens>()!;
    final says = PeopleWords.of(context);
    final without = faces.where((face) => face.person?.name == null).length;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: EdgeInsets.symmetric(horizontal: tokens.space4),
          child: Semantics(
            header: true,
            child: Text(says.inPhoto, style: theme.textTheme.titleSmall),
          ),
        ),
        for (final (at, face) in faces.indexed)
          ListTile(
            leading: FacePicture(
              face: face.id,
              loader: pictures,
              size: tokens.touchTarget,
            ),
            title: Text(
              face.person?.name ?? says.unnamed,
              semanticsLabel: face.person?.name == null
                  ? says.facePlace(at + 1)
                  : null,
            ),
            onTap: () => onPick(face),
          ),
        if (without > 0)
          Padding(
            padding: EdgeInsets.only(
              left: tokens.space4,
              right: tokens.space4,
              bottom: tokens.space2,
            ),
            child: Text(
              says.facesWithout(without),
              style: theme.textTheme.bodyMedium?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ),
      ],
    );
  }
}
