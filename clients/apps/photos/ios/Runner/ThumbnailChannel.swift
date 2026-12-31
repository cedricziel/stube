import Flutter
import Photos
import UIKit

/// Small pictures of the library's items from what the phone already holds. photo_manager always
/// allows the network for a thumbnail, so an item kept in iCloud would be downloaded for a list.
enum ThumbnailChannel {
  static let name = "dev.stube.photos/thumbnails"

  static func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(name: name, binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      guard call.method == "read",
        let arguments = call.arguments as? [String: Any],
        let id = arguments["id"] as? String,
        let side = arguments["side"] as? Int
      else {
        result(FlutterMethodNotImplemented)
        return
      }
      read(id: id, side: side, result: result)
    }
  }

  /// Answers JPEG bytes, or nil when the item is gone or has no picture on the phone.
  private static func read(id: String, side: Int, result: @escaping FlutterResult) {
    guard
      let asset = PHAsset.fetchAssets(withLocalIdentifiers: [id], options: nil).firstObject
    else {
      result(nil)
      return
    }
    let options = PHImageRequestOptions()
    options.isNetworkAccessAllowed = false
    options.deliveryMode = .opportunistic
    options.resizeMode = .fast
    var best: UIImage?
    var answered = false
    PHImageManager.default().requestImage(
      for: asset,
      targetSize: CGSize(width: side, height: side),
      contentMode: .aspectFill,
      options: options
    ) { image, info in
      // Called with a rough picture first and then with the final one, which is empty when
      // that one is only in iCloud. The rough one is kept for that.
      best = image ?? best
      let rough = (info?[PHImageResultIsDegradedKey] as? Bool) ?? false
      if rough || answered { return }
      answered = true
      let data = best?.jpegData(compressionQuality: 0.8)
      result(data.map { FlutterStandardTypedData(bytes: $0) })
    }
  }
}
