import 'package:flutter_test/flutter_test.dart';
import 'package:photos/backup/asset_model.dart' show ledgerResources;
import 'package:photos/backup/backup_policy.dart';

const _wifi = NetworkState(link: NetworkLink.wifi);
const _meteredWifi = NetworkState(link: NetworkLink.wifi, metered: true);
const _lowDataWifi = NetworkState(link: NetworkLink.wifi, constrained: true);
const _cellular = NetworkState(link: NetworkLink.cellular);
const _roaming = NetworkState(link: NetworkLink.cellular, roaming: true);
const _offline = NetworkState(link: NetworkLink.none);

DeviceConditions _on(
  NetworkState network, {
  bool batterySaver = false,
  bool charging = false,
}) => DeviceConditions(
  network: network,
  batterySaver: batterySaver,
  charging: charging,
);

void main() {
  group('the defaults', () {
    test('are_wifi_only_pausing_on_battery_saver_with_videos', () {
      const policy = BackupPolicy();
      expect(policy.cellular, CellularUse.never);
      expect(policy.pauseOnBatterySaver, isTrue);
      expect(policy.onlyWhileCharging, isFalse);
      expect(policy.includeVideos, isTrue);
      expect(policy.decide('photo', _on(_wifi)), BackupDecision.proceed);
      expect(policy.decide('video', _on(_wifi)), BackupDecision.proceed);
    });
  });

  group('the network', () {
    test('wifi_only_waits_on_cellular', () {
      const policy = BackupPolicy();
      for (final resource in ledgerResources) {
        expect(
          policy.decide(resource, _on(_cellular)),
          BackupDecision.waitingForWifi,
          reason: resource,
        );
      }
    });

    test('cellular_photos_only_defers_videos', () {
      const policy = BackupPolicy(cellular: CellularUse.photos);
      expect(policy.decide('photo', _on(_cellular)), BackupDecision.proceed);
      expect(
        policy.decide('video', _on(_cellular)),
        BackupDecision.waitingForWifi,
      );
      expect(
        policy.decide('paired_video', _on(_cellular)),
        BackupDecision.waitingForWifi,
      );
      expect(policy.decide('video', _on(_wifi)), BackupDecision.proceed);
    });

    test('cellular_photos_and_videos_sends_both', () {
      const policy = BackupPolicy(cellular: CellularUse.photosAndVideos);
      expect(policy.decide('photo', _on(_cellular)), BackupDecision.proceed);
      expect(policy.decide('video', _on(_cellular)), BackupDecision.proceed);
    });

    test('metered_wifi_counts_as_cellular', () {
      const wifiOnly = BackupPolicy();
      expect(
        wifiOnly.decide('photo', _on(_meteredWifi)),
        BackupDecision.waitingForWifi,
      );
      const photos = BackupPolicy(cellular: CellularUse.photos);
      expect(photos.decide('photo', _on(_meteredWifi)), BackupDecision.proceed);
      expect(
        photos.decide('video', _on(_meteredWifi)),
        BackupDecision.waitingForWifi,
      );
    });

    test('low_data_mode_counts_as_cellular', () {
      expect(
        const BackupPolicy().decide('photo', _on(_lowDataWifi)),
        BackupDecision.waitingForWifi,
      );
      expect(
        const BackupPolicy(cellular: CellularUse.photosAndVideos)
            .decide('video', _on(_lowDataWifi)),
        BackupDecision.proceed,
      );
    });

    test('roaming_never_uploads_whatever_the_policy_or_the_run', () {
      const policy = BackupPolicy(cellular: CellularUse.photosAndVideos);
      for (final origin in RunOrigin.values) {
        expect(
          policy.decide('photo', _on(_roaming), origin: origin),
          BackupDecision.roaming,
        );
      }
    });

    test('roaming_flag_on_wifi_does_not_stop_a_wifi_upload', () {
      const wifiWhileRoaming = NetworkState(
        link: NetworkLink.wifi,
        roaming: true,
      );
      expect(
        const BackupPolicy().decide('photo', _on(wifiWhileRoaming)),
        BackupDecision.proceed,
      );
    });

    test('no_network_waits_for_one', () {
      for (final origin in RunOrigin.values) {
        expect(
          const BackupPolicy().decide('photo', _on(_offline), origin: origin),
          BackupDecision.offline,
        );
      }
    });
  });

  group('power', () {
    test('battery_saver_stops_after_current_request', () {
      const policy = BackupPolicy();
      var conditions = _on(_wifi);
      final sent = <String>[];
      // The run asks before every request; the first is under way when battery saver turns on.
      for (final resource in ['photo', 'photo', 'photo']) {
        if (policy.decide(resource, conditions) != BackupDecision.proceed) {
          break;
        }
        sent.add(resource);
        conditions = _on(_wifi, batterySaver: true);
      }
      expect(sent, ['photo']);
      expect(policy.decide('photo', conditions), BackupDecision.batterySaver);
    });

    test('battery_saver_is_ignored_when_the_policy_does_not_pause_on_it', () {
      const policy = BackupPolicy(pauseOnBatterySaver: false);
      expect(
        policy.decide('photo', _on(_wifi, batterySaver: true)),
        BackupDecision.proceed,
      );
    });

    test('only_while_charging_waits_for_the_charger', () {
      const policy = BackupPolicy(onlyWhileCharging: true);
      expect(
        policy.decide('photo', _on(_wifi)),
        BackupDecision.waitingForCharger,
      );
      expect(
        policy.decide('photo', _on(_wifi, charging: true)),
        BackupDecision.proceed,
      );
    });

    test('explicit_run_ignores_battery_saver_not_network', () {
      const policy = BackupPolicy();
      final saver = _on(_wifi, batterySaver: true);
      expect(
        policy.decide('photo', saver, origin: RunOrigin.explicit),
        BackupDecision.proceed,
      );
      expect(policy.decide('photo', saver), BackupDecision.batterySaver);
      expect(
        policy.decide(
          'photo',
          _on(_cellular, batterySaver: true),
          origin: RunOrigin.explicit,
        ),
        BackupDecision.waitingForWifi,
      );
    });

    test('explicit_run_still_waits_for_the_charger_the_person_asked_for', () {
      const policy = BackupPolicy(onlyWhileCharging: true);
      expect(
        policy.decide('photo', _on(_wifi), origin: RunOrigin.explicit),
        BackupDecision.waitingForCharger,
      );
    });
  });

  group('videos', () {
    test('excluded_videos_are_skipped_on_any_network_and_photos_are_not', () {
      const policy = BackupPolicy(
        cellular: CellularUse.photosAndVideos,
        includeVideos: false,
      );
      for (final network in [_wifi, _cellular]) {
        expect(policy.decide('video', _on(network)), BackupDecision.videosOff);
        expect(
          policy.decide('paired_video', _on(network)),
          BackupDecision.videosOff,
        );
        expect(policy.decide('photo', _on(network)), BackupDecision.proceed);
        expect(
          policy.decide('alternate', _on(network)),
          BackupDecision.proceed,
        );
      }
    });

    test('an_unknown_resource_is_refused', () {
      expect(
        () => const BackupPolicy().decide('sidecar', _on(_wifi)),
        throwsArgumentError,
      );
    });
  });

  group('the network verdict another upload can reuse', () {
    test('mobile_data_without_opt_in_waits_for_wifi', () {
      expect(
        networkWait(_cellular, cellularAllowed: false),
        NetworkWait.waitingForWifi,
      );
      expect(
        networkWait(_meteredWifi, cellularAllowed: false),
        NetworkWait.waitingForWifi,
      );
      expect(
        networkWait(_lowDataWifi, cellularAllowed: false),
        NetworkWait.waitingForWifi,
      );
      expect(networkWait(_wifi, cellularAllowed: false), isNull);
    });

    test('an_opt_in_allows_cellular_but_never_roaming_or_offline', () {
      expect(networkWait(_cellular, cellularAllowed: true), isNull);
      expect(networkWait(_meteredWifi, cellularAllowed: true), isNull);
      expect(networkWait(_roaming, cellularAllowed: true), NetworkWait.roaming);
      expect(networkWait(_offline, cellularAllowed: true), NetworkWait.offline);
    });
  });
}
