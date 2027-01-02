import 'dart:async';

import 'package:flutter/widgets.dart';

import 'device_zone.dart';

/// Tells a page that the day of the device has changed while it stayed open.
///
/// It looks once a minute instead of waiting for midnight: a Mac that slept does not count the
/// time, and the clock can be put forward. It rests while the page or the app is not on screen,
/// as coming back reads the page again.
mixin DayWatch<T extends StatefulWidget> on State<T> {
  Timer? _look;
  DateTime? _day;
  bool _shown = false, _hidden = false;
  late final AppLifecycleListener _app;

  /// The clock of the page.
  DateTime clock();

  /// The device, now in [zone], has another day than at the last look.
  void newDay(DeviceZone? zone);

  @override
  void initState() {
    super.initState();
    _app = AppLifecycleListener(
      onHide: () => _watch(hidden: true),
      onShow: () => _watch(hidden: false),
    );
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _watch(shown: TickerMode.valuesOf(context).enabled);
  }

  @override
  void dispose() {
    _look?.cancel();
    _app.dispose();
    super.dispose();
  }

  void _watch({bool? shown, bool? hidden}) {
    _shown = shown ?? _shown;
    _hidden = hidden ?? _hidden;
    if (!_shown || _hidden) {
      _look?.cancel();
      _look = null;
      _day = null;
    } else if (_look == null) {
      unawaited(_readDay());
    }
  }

  Future<void> _readDay() async {
    _look = Timer(const Duration(minutes: 1), () => unawaited(_readDay()));
    final zone = await deviceZone();
    if (!mounted || _look == null) return;
    final now = deviceTime(clock(), zone);
    final day = DateTime.utc(now.year, now.month, now.day);
    final before = _day;
    _day = day;
    if (before != null && before != day) newDay(zone);
  }
}
