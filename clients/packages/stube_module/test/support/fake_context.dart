import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:stube_api/stube_api.dart';
import 'package:stube_module/stube_module.dart';

/// A context that answers every member with an inert value.
class FakeNativeModuleContext implements NativeModuleContext {
  @override
  String get contractVersion => webContractVersion;

  @override
  ModuleInfo get module => const ModuleInfo(id: 'photos', version: '0.1.0');

  @override
  String get basePath => '/app/photos';

  @override
  SessionInfo get session => const SessionInfo(
    kind: SessionKind.user,
    accountId: 'stube:core:account:1',
    householdId: 'stube:core:household:1',
    role: 'member',
    displayName: 'Ada',
    locale: 'en',
    timeZone: 'UTC',
    scopes: ['photos:read'],
  );

  @override
  StubeClient get api => StubeClient(baseUrl: Uri.parse('https://home.test'));

  @override
  ThemeState get theme => const ThemeState(
    scheme: ThemeScheme.light,
    contrast: ThemeContrast.normal,
    reducedMotion: false,
  );

  @override
  Stream<ThemeState> get themeChanges => const Stream.empty();

  @override
  EventAccess get events => throw UnimplementedError();

  @override
  ObjectAccess get objects => throw UnimplementedError();

  @override
  DragAndDrop get dnd => throw UnimplementedError();

  @override
  BackgroundControl get background => throw UnimplementedError();

  @override
  void progress(String taskId, TaskProgress? state) {}

  @override
  void toast(String message, {ToastOptions? options}) {}

  @override
  Future<void> openModule(String moduleId, {String? path}) async {}

  @override
  Future<void> get disposed => Completer<void>().future;

  @override
  WindowHandle get window => throw UnimplementedError();

  @override
  ModuleRoute get route => const ModuleRoute(path: '/');

  @override
  Stream<ModuleRoute> get routeChanges => const Stream.empty();

  @override
  void navigate(String path, {bool replace = false}) {}

  @override
  ModuleIntent? get intent => null;
}

/// A native module that builds an empty box.
class FakeNativeModule implements NativeModule {
  /// A module [id] written for the web contract range [contract].
  const FakeNativeModule(this.id, {this.contract = '^1'});

  @override
  final String id;

  @override
  final String contract;

  @override
  Widget build(BuildContext context, NativeModuleContext ctx) =>
      const SizedBox();
}
