import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:webview_flutter/webview_flutter.dart';
import 'package:webview_flutter_android/webview_flutter_android.dart';
import 'package:webview_flutter_wkwebview/webview_flutter_wkwebview.dart';

/// Opens the system document picker and returns what the person chose (mobile-apps task 25.7).
abstract interface class DocumentPicker {
  /// Asks for one document, or several when [multiple], limited to [mimeTypes] (empty: any).
  ///
  /// Returns the `content:` URIs of the chosen documents, and an empty list when the person
  /// cancelled. Each URI carries a read grant that ends with the app; none is kept.
  Future<List<String>> pick({
    required bool multiple,
    required List<String> mimeTypes,
  });
}

/// The picker `MainActivity` owns (`DocumentPicker.kt`): `ACTION_OPEN_DOCUMENT`, read only.
final class PlatformDocumentPicker implements DocumentPicker {
  /// Creates the platform picker.
  const PlatformDocumentPicker();

  /// The channel `MainActivity` answers on.
  static const channel = MethodChannel('dev.stube.general/document_picker');

  @override
  Future<List<String>> pick({
    required bool multiple,
    required List<String> mimeTypes,
  }) async =>
      await channel.invokeListMethod<String>('pick', {
        'multiple': multiple,
        'mimeTypes': mimeTypes,
      }) ??
      const [];
}

/// Answers a hosted page's file input on Android with the system document picker.
///
/// It selects only when the page asks to open one or several files, never for a camera, capture
/// or save, and only while [isCurrent] says the page is still the verified one of the active
/// account and household: before the picker opens and again when it returns, so a late answer for
/// a page that ended reaches nobody. Everything that goes wrong is an empty selection; the
/// result, the file names and the URIs are never logged, and no file content passes through here.
final class FileSelection {
  /// Creates the selection for one mount.
  FileSelection({
    required this.isCurrent,
    this.picker = const PlatformDocumentPicker(),
  });

  /// Whether the page that asked is still the current verified page of its module.
  final bool Function() isCurrent;

  /// Opens the system picker.
  final DocumentPicker picker;

  bool _open = false;

  /// The URIs of the files the person chose for [params], or none.
  Future<List<String>> select(FileSelectorParams params) async {
    final multiple = params.mode == FileSelectorMode.openMultiple;
    if (_open ||
        params.isCaptureEnabled ||
        !(multiple || params.mode == FileSelectorMode.open) ||
        !isCurrent()) {
      return const [];
    }
    _open = true;
    try {
      final picked = await picker.pick(
        multiple: multiple,
        mimeTypes: safeMimeTypes(params.acceptTypes),
      );
      if (!isCurrent()) return const [];
      final granted = [
        for (final uri in picked)
          if (Uri.tryParse(uri)?.scheme == 'content') uri,
      ];
      return multiple ? granted : granted.take(1).toList();
    } on Object {
      return const [];
    } finally {
      _open = false;
    }
  }

  static final _mimeType = RegExp(
    r'^[a-z0-9][a-z0-9!#$&^_.+-]{0,126}/(?:\*|[a-z0-9][a-z0-9!#$&^_.+-]{0,126})$',
  );

  /// The MIME types of an `accept` list that are safe to hand the picker: well formed, lowercase,
  /// once each and at most 16. An extension, a malformed entry or `*/*` is not a MIME type, and a
  /// list with none left means any type; the page checks what it was given anyway.
  static List<String> safeMimeTypes(List<String> accept) {
    final types = <String>{};
    for (final entry in accept) {
      final type = entry.trim().toLowerCase();
      if (type == '*/*') return const [];
      if (_mimeType.hasMatch(type)) types.add(type);
      if (types.length == 16) break;
    }
    return types.toList();
  }
}

/// Lets macOS open its file window for the file inputs of hosted pages (`FileChooser.swift`).
///
/// A web view opens none by itself there. The window, what may be chosen in it and what the page
/// gets stay on the native side; it only asks here, before it opens the window and again before it
/// hands anything over, whether the page that asked is still the current one.
abstract final class MacFileChooser {
  /// The channel `FileChooser.swift` answers and asks on.
  static const channel = MethodChannel('dev.stube.general/file_chooser');

  static final _pages = <int, bool Function()>{};

  /// Lets the page in the web view [view] choose files while [isCurrent] says so, until the
  /// returned function is called.
  static void Function() attach(int view, bool Function() isCurrent) {
    channel.setMethodCallHandler(_answer);
    _pages[view] = isCurrent;
    unawaited(_attach(view));
    return () => _pages.remove(view);
  }

  static Future<void> _attach(int view) async {
    try {
      await channel.invokeMethod<bool>('attach', view);
    } on Object {
      // Without it a file input does nothing, as it did before.
    }
  }

  static Future<bool> _answer(MethodCall call) async =>
      call.method == 'mayChoose' && (_pages[call.arguments]?.call() ?? false);
}

/// Answers the file input of [controller]'s page with [selection] on Android and macOS, until the
/// returned function is called.
///
/// Other platforms keep their own picker: nothing is registered there.
void Function() attachFileSelection(
  WebViewController controller,
  FileSelection selection,
) {
  final platform = controller.platform;
  if (platform is AndroidWebViewController) {
    unawaited(_register(platform, selection));
  } else if (platform is WebKitWebViewController &&
      defaultTargetPlatform == TargetPlatform.macOS) {
    return MacFileChooser.attach(
      platform.webViewIdentifier,
      selection.isCurrent,
    );
  }
  return () {};
}

Future<void> _register(
  AndroidWebViewController platform,
  FileSelection selection,
) async {
  try {
    await platform.setOnShowFileSelector(selection.select);
  } on Object {
    // Without a selector the input does nothing, as it did before.
  }
}
