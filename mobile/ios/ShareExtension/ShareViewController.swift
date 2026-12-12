import UIKit
import UniformTypeIdentifiers

/// 다른 앱의 「공유」로 받은 사진·파일·글을 본 앱에 넘긴다. 앱 그룹 없이 넘기는 길이다 — 앱 그룹은 개발자 사이트에
/// 로그인해야만 만들 수 있고 API 키로는 못 만든다. 같은 팀 앱끼리만 보이는 이름 붙은 대지에 두고 본 앱을 연다.
/// 본 앱이 꺼내 가며 지운다(`AppDelegate` 의 `kasaterm/attach` `takeShared`).
final class ShareViewController: UIViewController {
  static let board = UIPasteboard.Name("com.debimarlene.kasaterm.share")
  static let manifestType = "com.debimarlene.kasaterm.share.manifest"
  static let fileType = "com.debimarlene.kasaterm.share.file"
  /// 확장은 기억이 120MB 남짓이라 대지로 넘길 수 있는 양에 선을 긋는다.
  static let limit = 60 << 20

  private var started = false

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = .clear
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    guard !started else { return }
    started = true
    Task { await hand() }
  }

  private func hand() async {
    let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
    var files: [[String: Any]] = []
    var blobs: [Data] = []
    var texts: [String] = []
    var total = 0
    for provider in providers {
      if let file = await Self.file(provider) {
        total += file.data.count
        if total > Self.limit { return fail("한 번에 60 MB까지 보낼 수 있어요.") }
        files.append(["name": file.name, "image": file.image])
        blobs.append(file.data)
      } else if let text = await Self.text(provider) {
        texts.append(text)
      }
    }
    if files.isEmpty && texts.isEmpty { return fail("보낼 수 있는 것이 없어요.") }
    let id = UUID().uuidString
    let manifest: [String: Any] = ["id": id, "files": files, "text": texts.joined(separator: "\n")]
    guard let json = try? JSONSerialization.data(withJSONObject: manifest),
          let board = UIPasteboard(name: Self.board, create: true) else { return fail("넘기지 못했어요.") }
    board.items = [[Self.manifestType: json]] + blobs.map { [Self.fileType: $0] }
    var link = URLComponents()
    link.scheme = "kasaterm"
    link.host = "open"
    link.queryItems = [URLQueryItem(name: "share", value: id)]
    if let url = link.url { open(url) }
    extensionContext?.completeRequest(returningItems: nil)
  }

  /// 확장에서는 앱을 여는 공식 길이 없다 — 응답 사슬에서 앱 객체를 찾아 그 `open` 을 셀렉터로 부른다. 플러터 빌드가 확장에
  /// `APPLICATION_EXTENSION_API_ONLY=YES` 를 강제해 `UIApplication.open` 을 직접 쓸 수 없고, 옛 `openURL:` 은 iOS 18 에서 없어졌다.
  private func open(_ url: URL) {
    typealias Open = @convention(c) (AnyObject, Selector, NSURL, NSDictionary, (@convention(block) (Bool) -> Void)?) -> Void
    let selector = NSSelectorFromString("openURL:options:completionHandler:")
    var responder: UIResponder? = self
    while let r = responder {
      if r.responds(to: selector), let imp = r.method(for: selector) {
        unsafeBitCast(imp, to: Open.self)(r, selector, url as NSURL, NSDictionary(), nil)
        return
      }
      responder = r.next
    }
  }

  private func fail(_ message: String) {
    let alert = UIAlertController(title: "카사텀", message: message, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: "확인", style: .default) { [weak self] _ in
      self?.extensionContext?.completeRequest(returningItems: nil)
    })
    present(alert, animated: true)
  }

  private static func file(_ p: NSItemProvider) async -> (name: String, data: Data, image: Bool)? {
    // 웹 주소·글은 파일이 아니다 — 받는 쪽 입력칸에 글로 넣는다.
    if p.hasItemConformingToTypeIdentifier(UTType.url.identifier) && !p.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
      return nil
    }
    if p.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) && p.registeredTypeIdentifiers.count == 1 {
      return nil
    }
    let image = p.hasItemConformingToTypeIdentifier(UTType.image.identifier)
    let type = image ? UTType.image.identifier
      : p.registeredTypeIdentifiers.first { UTType($0)?.conforms(to: .data) ?? false } ?? UTType.data.identifier
    let suggested = p.suggestedName
    return await withCheckedContinuation { done in
      // 넘겨받은 파일 주소는 이 처리기 안에서만 살아 있다 — 안에서 읽는다.
      _ = p.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
        guard let url, let data = try? Data(contentsOf: url) else { return done.resume(returning: nil) }
        var name = url.lastPathComponent
        if let suggested, !suggested.isEmpty, !name.contains(suggested) {
          let ext = url.pathExtension
          name = ext.isEmpty || suggested.hasSuffix(".\(ext)") ? suggested : "\(suggested).\(ext)"
        }
        done.resume(returning: (name, data, image))
      }
    }
  }

  private static func text(_ p: NSItemProvider) async -> String? {
    for type in [UTType.url, UTType.plainText] where p.hasItemConformingToTypeIdentifier(type.identifier) {
      let item = try? await p.loadItem(forTypeIdentifier: type.identifier)
      if let url = item as? URL { return url.absoluteString }
      if let text = item as? String { return text }
      if let data = item as? Data, let text = String(data: data, encoding: .utf8) { return text }
    }
    return nil
  }
}
