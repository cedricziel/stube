import 'dart:io';

import 'package:flutter_file_dialog/flutter_file_dialog.dart';
import 'package:path_provider/path_provider.dart';
import 'package:stube_module/stube_module.dart';

/// The platform's own save dialog: the Storage Access Framework's create-document sheet on
/// Android and the document picker's export on iOS (`flutter_file_dialog`).
///
/// The dialog copies from a file in the app's cache, so the bytes never pass through Dart memory
/// whole, and a cancel answers null, which is false here, not an error. The person picks the place;
/// the app gets no path it could write to later.
final class PlatformSaveDialog implements SaveDialog {
  /// Creates the dialog. A test passes [showDialog] and [cacheDirectory] instead of the platform.
  const PlatformSaveDialog({
    this.showDialog = _show,
    this.cacheDirectory = getTemporaryDirectory,
  });

  /// Shows the platform dialog; the saved location, or null when the person cancelled.
  final Future<String?> Function(SaveFileDialogParams params) showDialog;

  /// The app's cache folder.
  final Future<Directory> Function() cacheDirectory;

  @override
  Future<Directory> createScratchDirectory() async =>
      (await cacheDirectory()).createTemp('stube-save-');

  @override
  Future<bool> save({required String sourcePath}) async =>
      await showDialog(
        // The source already has its display name. A separate name would make
        // the iOS plugin overwrite a same-named entry in the shared temp folder.
        SaveFileDialogParams(sourceFilePath: sourcePath),
      ) !=
      null;
}

Future<String?> _show(SaveFileDialogParams params) =>
    FlutterFileDialog.saveFile(params: params);
