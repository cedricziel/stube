import 'asset_model.dart';

/// How the phone is connected, as the platform reports it.
enum NetworkLink {
  /// No network.
  none,

  /// Wi-Fi (or another link the platform does not treat as mobile data).
  wifi,

  /// A mobile data connection.
  cellular,
}

/// The network the phone is on right now.
final class NetworkState {
  /// A network of kind [link]. [metered] is the platform's metered flag, [constrained] is
  /// Low Data Mode or Data Saver, and [roaming] is set while the mobile radio roams.
  const NetworkState({
    required this.link,
    this.metered = false,
    this.constrained = false,
    this.roaming = false,
  });

  /// The kind of link.
  final NetworkLink link;

  /// The platform calls the network metered.
  final bool metered;

  /// Low Data Mode (iOS) or Data Saver (Android) applies to the network.
  final bool constrained;

  /// The mobile radio roams. Only a mobile link roams: Wi-Fi is not roaming whatever the radio
  /// does.
  final bool roaming;

  /// Mobile data, a metered network or one in a data-saving mode: all spend the person's data
  /// allowance, so all wait unless the person allowed cellular (mobile-apps D7).
  bool get countsAsCellular =>
      link == NetworkLink.cellular ||
      (link == NetworkLink.wifi && (metered || constrained));

  /// Roaming on mobile data.
  bool get isRoaming => link == NetworkLink.cellular && roaming;
}

/// Why the network does not allow an upload now.
enum NetworkWait {
  /// There is no network.
  offline,

  /// Mobile data while roaming, which never uploads.
  roaming,

  /// Only unmetered, unconstrained Wi-Fi may be used, and this is not one.
  waitingForWifi,
}

/// Whether the network allows an upload, `null` when it does. [cellularAllowed] says whether
/// the person allowed mobile data for what is about to be sent: a backup policy derives it from
/// its setting, and another upload (a share import) from its own per-share choice. Roaming
/// never uploads, and no choice changes that.
NetworkWait? networkWait(
  NetworkState network, {
  required bool cellularAllowed,
}) {
  if (network.link == NetworkLink.none) {
    return NetworkWait.offline;
  }
  if (network.isRoaming) {
    return NetworkWait.roaming;
  }
  if (network.countsAsCellular && !cellularAllowed) {
    return NetworkWait.waitingForWifi;
  }
  return null;
}

/// What the phone is doing when a backup run asks whether it may send.
final class DeviceConditions {
  /// The state of the network and the battery.
  const DeviceConditions({
    required this.network,
    this.batterySaver = false,
    this.charging = false,
  });

  /// The network now.
  final NetworkState network;

  /// Battery saver (Android) or Low Power Mode (iOS) is on.
  final bool batterySaver;

  /// The phone is charging.
  final bool charging;
}

/// Where a run came from.
enum RunOrigin {
  /// The scheduler started it (periodic work, a new-media trigger, a background task).
  scheduled,

  /// The person tapped "Back up now" (or the first backup after onboarding).
  explicit,
}

/// Which network a backup may use besides unmetered Wi-Fi.
enum CellularUse {
  /// Wi-Fi only (the default).
  never,

  /// Mobile data for photos; videos wait for Wi-Fi.
  photos,

  /// Mobile data for photos and videos.
  photosAndVideos,
}

/// Whether one resource may be sent now, and if not, why.
enum BackupDecision {
  /// Send it.
  proceed,

  /// The policy leaves videos out.
  videosOff,

  /// Battery saver or Low Power Mode is on: "Paused: battery saver".
  batterySaver,

  /// The policy wants the phone charging.
  waitingForCharger,

  /// Not on an allowed network: "Waiting for Wi-Fi".
  waitingForWifi,

  /// Roaming, which never uploads.
  roaming,

  /// No network.
  offline,
}

/// Whether [resource], one of [ledgerResources], is a video: a video asset or the video half
/// of a Live Photo.
bool isVideoResource(String resource) {
  if (!ledgerResources.contains(resource)) {
    throw ArgumentError('resource is not a ledger resource');
  }
  return resource == 'video' || resource == 'paired_video';
}

/// The person's backup preferences and what they allow (mobile-apps D7, D8).
///
/// Pure: the engine asks before every request ([decide]) with the conditions it just read, so
/// a run whose phone enters battery saver stops after the request under way.
final class BackupPolicy {
  /// A policy; the defaults are Wi-Fi only, pause on battery saver, any power state, videos
  /// included.
  const BackupPolicy({
    this.cellular = CellularUse.never,
    this.pauseOnBatterySaver = true,
    this.onlyWhileCharging = false,
    this.includeVideos = true,
  });

  /// The mobile data the backup may use.
  final CellularUse cellular;

  /// Stop on battery saver or Low Power Mode.
  final bool pauseOnBatterySaver;

  /// Back up only while the phone charges.
  final bool onlyWhileCharging;

  /// Back up videos.
  final bool includeVideos;

  /// Whether [resource] (one of [ledgerResources]) may be sent under [conditions] by a run of
  /// [origin].
  ///
  /// An [RunOrigin.explicit] run ignores battery saver only: the person asked for it now. The
  /// network rules, roaming, the charger the person required and the videos the person left
  /// out still apply.
  BackupDecision decide(
    String resource,
    DeviceConditions conditions, {
    RunOrigin origin = RunOrigin.scheduled,
  }) {
    final video = isVideoResource(resource);
    if (video && !includeVideos) {
      return BackupDecision.videosOff;
    }
    if (pauseOnBatterySaver &&
        conditions.batterySaver &&
        origin == RunOrigin.scheduled) {
      return BackupDecision.batterySaver;
    }
    if (onlyWhileCharging && !conditions.charging) {
      return BackupDecision.waitingForCharger;
    }
    final cellularAllowed = switch (cellular) {
      CellularUse.never => false,
      CellularUse.photos => !video,
      CellularUse.photosAndVideos => true,
    };
    return switch (networkWait(
      conditions.network,
      cellularAllowed: cellularAllowed,
    )) {
      null => BackupDecision.proceed,
      NetworkWait.offline => BackupDecision.offline,
      NetworkWait.roaming => BackupDecision.roaming,
      NetworkWait.waitingForWifi => BackupDecision.waitingForWifi,
    };
  }
}
