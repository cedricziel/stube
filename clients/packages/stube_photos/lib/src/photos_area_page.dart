import 'package:http/http.dart' as http;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_part_library.dart';
import 'photos_send_copy.dart';
import 'texts/map_words.dart';

/// The closest place that all photos of [cluster] share.
String? photosClusterPlace(PhotosMapCluster cluster) =>
    cluster.place?.city ?? cluster.place?.region ?? cluster.place?.countryName;

/// The photos taken in one area of the map, by month.
class PhotosAreaPage extends StatefulWidget {
  /// Creates the page for the photos of [cluster].
  const PhotosAreaPage({
    required this.cluster,
    required this.session,
    required this.httpClient,
    required this.isCurrent,
    required this.onAuthenticationFailure,
    this.onSignInAgain,
    this.copies,
    this.now,
    super.key,
  });

  /// The photos as the map showed them.
  final PhotosMapCluster cluster;

  /// The account that looks.
  final AccountSession session;

  /// Shared HTTP transport.
  final http.Client httpClient;

  /// Confirms requests still belong to this session.
  final bool Function() isCurrent;

  /// Ends the expired account through its account-scoped sign-out path.
  final Future<void> Function(AccountSession session) onAuthenticationFailure;

  /// Asks the person to sign in again from the photos here.
  final Future<void> Function(AccountSession session)? onSignInAgain;

  /// Sends and saves copies of the photos; null where the app cannot.
  final PhotosSendCopyService? copies;

  /// Where the page reads the time.
  final DateTime Function()? now;

  @override
  State<PhotosAreaPage> createState() => _PhotosAreaPageState();
}

class _PhotosAreaPageState extends State<PhotosAreaPage> {
  /// How many parts of the page show a selection; its bar then takes the place of this one's.
  int _selecting = 0;

  @override
  Widget build(BuildContext context) =>
      StubeTranslated(child: Builder(builder: _page));

  Widget _page(BuildContext context) {
    final says = MapWords.of(context);
    final area = widget.cluster.area;
    return StubeSelectionHost(
      changed: (change) {
        if (mounted) setState(() => _selecting += change);
      },
      child: Scaffold(
        appBar: _selecting > 0
            ? null
            : StubePageBar(
                title: photosClusterPlace(widget.cluster) ?? says.area,
                backLabel: says.back,
                autofocusBack: true,
                onBack: () => Navigator.pop(context),
              ),
        body: SafeArea(
          top: false,
          bottom: false,
          child: PhotosPartLibrary(
            session: widget.session,
            httpClient: widget.httpClient,
            isCurrent: widget.isCurrent,
            onAuthenticationFailure: widget.onAuthenticationFailure,
            onSignInAgain: widget.onSignInAgain,
            readMonths: (photos) => photos.listTimelineBuckets(area: area),
            readMonth: (photos, key) =>
                photos.getTimelineBucket(key: key, area: area),
            copies: widget.copies,
            now: widget.now,
          ),
        ),
      ),
    );
  }
}
