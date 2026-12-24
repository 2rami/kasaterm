import Foundation

/// 앱이 앱 그룹 `widget/` 에 적어 두는 지금 상태. 위젯은 네트워크를 쓰지 않는다 — 연결 열쇠를 확장에 나누지 않으려는 것이다.
struct WidgetFeed: Codable, Equatable {
  struct Pane: Codable, Equatable, Identifiable {
    var id: String
    var name: String
    var title: String
    var slug: String?
    var machine: String?
    var pane: String
    /// 사람을 기다리는 까닭(「승인」·「질문」). 일하는 칸에는 없다.
    var ask: String?

    var link: URL {
      var c = URLComponents()
      c.scheme = "kasaterm"
      c.host = "open"
      c.queryItems = [URLQueryItem(name: "pane", value: pane)]
      if let machine, !machine.isEmpty { c.queryItems?.append(URLQueryItem(name: "machine", value: machine)) }
      return c.url ?? URL(string: "kasaterm://open")!
    }
  }

  var at: Date
  var waiting: [Pane]
  var working: [Pane]

  var idle: Bool { waiting.isEmpty && working.isEmpty }

  static let group = "group.com.debimarlene.kasaterm"

  static var folder: URL? {
    FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)?
      .appendingPathComponent("widget", isDirectory: true)
  }

  static func read() -> WidgetFeed? {
    guard let folder, let data = try? Data(contentsOf: folder.appendingPathComponent("state.json")) else { return nil }
    let decoder = JSONDecoder()
    decoder.dateDecodingStrategy = .secondsSince1970
    return try? decoder.decode(WidgetFeed.self, from: data)
  }

  /// 앱이 데스크톱에서 받아 둔 걷는 그림 한 장. 테마를 갈아입으면 앱이 덮어쓴다.
  static func art(_ slug: String?) -> URL? {
    guard let slug, !slug.contains("/"), let url = folder?.appendingPathComponent("art/\(slug).png"),
          FileManager.default.fileExists(atPath: url.path) else { return nil }
    return url
  }

  /// 이보다 오래된 상태는 「지금」이라 말하지 않는다 — 앱이 못 깨어난 사이 일이 끝났을 수 있다.
  static let staleAfter: TimeInterval = 45 * 60
}
