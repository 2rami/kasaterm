import Flutter
import WidgetKit

/// 다트 `home_widget.dart` 가 준 상태와 그림을 앱 그룹 `widget/` 에 적고 위젯을 다시 그리게 한다.
enum WidgetBridge {
  private static let queue = DispatchQueue(label: "kasaterm.widget", qos: .utility)

  static func handle(_ call: FlutterMethodCall, result: @escaping FlutterResult) {
    let args = call.arguments as? [String: Any]
    switch call.method {
    case "put":
      let state = args?["state"] as? String
      let art = (args?["art"] as? [String: FlutterStandardTypedData] ?? [:]).mapValues(\.data)
      finish(result) { try write(state: state, art: art) }
    case "clear":
      finish(result) {
        if let folder, FileManager.default.fileExists(atPath: folder.path) { try FileManager.default.removeItem(at: folder) }
      }
    default:
      result(FlutterMethodNotImplemented)
    }
  }

  private static var folder: URL? {
    FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.com.debimarlene.kasaterm")?
      .appendingPathComponent("widget", isDirectory: true)
  }

  private static func finish(_ result: @escaping FlutterResult, _ work: @escaping () throws -> Void) {
    queue.async {
      var failure: Error?
      do { try work() } catch { failure = error }
      if failure == nil { WidgetCenter.shared.reloadAllTimelines() }
      DispatchQueue.main.async {
        result(failure.map { FlutterError(code: "widget", message: $0.localizedDescription, details: nil) })
      }
    }
  }

  private static func write(state: String?, art: [String: Data]) throws {
    guard let folder, let state else { throw CocoaError(.fileNoSuchFile) }
    let shelf = folder.appendingPathComponent("art", isDirectory: true)
    // 잠긴 화면에서도 위젯이 읽어야 한다 — 첫 잠금 해제 뒤로는 열려 있게 둔다.
    let open: [FileAttributeKey: Any] = [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication]
    try FileManager.default.createDirectory(at: shelf, withIntermediateDirectories: true, attributes: open)
    for (slug, png) in art where !slug.contains("/") && !slug.hasPrefix(".") {
      try png.write(to: shelf.appendingPathComponent("\(slug).png"), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }
    try Data(state.utf8).write(to: folder.appendingPathComponent("state.json"), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
  }
}
