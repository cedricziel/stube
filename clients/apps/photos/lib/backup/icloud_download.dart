import 'package:flutter/foundation.dart';

/// How far the download of one library item from iCloud is, between 0 and 1.
typedef ICloudDownload = ({String localId, double fraction});

/// The item the backup is fetching from iCloud now, or null. PhotoKit reports it only in the
/// isolate that asked, so a background run shows nothing here.
final iCloudDownload = ValueNotifier<ICloudDownload?>(null);
