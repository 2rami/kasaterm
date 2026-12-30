import UIKit
import UniformTypeIdentifiers

/// 다른 앱의 「공유」로 받은 사진·파일·글을 본 앱에 넘긴다. 앱 그룹 폴더 `share/<id>/` 에 파일을 그대로 복사하고
/// `manifest.json` 을 남긴 뒤 본 앱을 연다. 본 앱이 꺼내 가며 지운다(`AppDelegate` 의 `kasaterm/attach` `takeShared`).
/// 기억에 올리지 않고 복사하므로 확장의 기억 한도(120MB 남짓)에 걸리지 않는다.
final class ShareViewController: UIViewController {
  static let group = "group.com.debimarlene.kasaterm"
  /// 컴퓨터가 파일 하나를 받는 한도(`Server.maxFileBytes`)와 같다.
  static let fileLimit = 60 << 20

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
    guard let root = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: Self.group) else {
      return fail("넘기지 못했어요.")
    }
    let id = UUID().uuidString
    let dir = root.appendingPathComponent("share/\(id)", isDirectory: true)
    do { try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true) } catch { return fail("넘기지 못했어요.") }
    let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
    var files: [[String: Any]] = []
    var texts: [String] = []
    for provider in providers {
      switch await Self.file(provider, into: dir, index: files.count + 1) {
      case .copied(let name, let file, let image):
        files.append(["name": name, "file": file, "image": image])
      case .tooBig:
        try? FileManager.default.removeItem(at: dir)
        return fail("파일 하나는 60 MB까지 보낼 수 있어요.")
      case .notFile:
        if let text = await Self.text(provider) { texts.append(text) }
      }
    }
    let manifest: [String: Any] = ["id": id, "files": files, "text": texts.joined(separator: "\n")]
    guard !files.isEmpty || !texts.isEmpty,
          let json = try? JSONSerialization.data(withJSONObject: manifest),
          (try? json.write(to: dir.appendingPathComponent("manifest.json"))) != nil else {
      try? FileManager.default.removeItem(at: dir)
      return fail(files.isEmpty && texts.isEmpty ? "보낼 수 있는 것이 없어요." : "넘기지 못했어요.")
    }
    var link = URLComponents()
    link.scheme = "kasaterm"
    link.host = "open"
    link.queryItems = [URLQueryItem(name: "share", value: id)]
    // 못 열어도 넘긴 것은 앱 그룹에 남아, 본 앱이 앞에 올 때 스스로 꺼내 간다(`pendingShare`).
    guard let url = link.url, await open(url) else { return fail("카사텀을 열면 이어서 보낼 수 있어요.") }
    extensionContext?.completeRequest(returningItems: nil)
  }

  /// 본 앱을 연다. 열렸는지 돌려준다.
  ///
  /// 확장에서는 앱을 여는 공식 길이 없다 — 응답 사슬에서 앱 객체를 찾아 그 `open` 을 셀렉터로 부른다. 플러터 빌드가 확장에
  /// `APPLICATION_EXTENSION_API_ONLY=YES` 를 강제해 `UIApplication.open` 을 직접 쓸 수 없고, 옛 `openURL:` 은 iOS 18 에서 없어졌다.
  /// 셀렉터만 보고 고르면 안 된다: iOS 27 부터 사슬 중간에 장면(`UIWindowScene`)이 서는데, 이름이 같은 `open` 의 둘째 값이 사전이 아니라
  /// 옵션 객체라 앱 객체처럼 부르면 그 자리에서 죽는다.
  private func open(_ url: URL) async -> Bool {
    var responder: UIResponder? = self
    while let r = responder, !(r is UIApplication) { responder = r.next }
    if let app = responder, await Self.open(url, through: app) { return true }
    guard let scene = view.window?.windowScene else { return false }
    return await Self.answered { done in scene.open(url, options: nil, completionHandler: done) }
  }

  private static func open(_ url: URL, through app: UIResponder) async -> Bool {
    typealias Open = @convention(c) (AnyObject, Selector, NSURL, NSDictionary, (@convention(block) (Bool) -> Void)?) -> Void
    let selector = NSSelectorFromString("openURL:options:completionHandler:")
    guard app.responds(to: selector), let imp = app.method(for: selector) else { return false }
    return await answered { done in unsafeBitCast(imp, to: Open.self)(app, selector, url as NSURL, NSDictionary(), done) }
  }

  /// 앱으로 넘어가며 답이 안 올 수도 있다 — 기다리다 공유창이 멎은 것처럼 남지 않게 3초에서 끊고, 열린 것으로 친다.
  private static func answered(_ ask: (@escaping (Bool) -> Void) -> Void) async -> Bool {
    await withCheckedContinuation { waiting in
      var left: CheckedContinuation<Bool, Never>? = waiting
      let answer = { (opened: Bool) in DispatchQueue.main.async { left?.resume(returning: opened); left = nil } }
      ask(answer)
      DispatchQueue.main.asyncAfter(deadline: .now() + 3) { answer(true) }
    }
  }

  private func fail(_ message: String) {
    let alert = UIAlertController(title: "카사텀", message: message, preferredStyle: .alert)
    alert.addAction(UIAlertAction(title: "확인", style: .default) { [weak self] _ in
      self?.extensionContext?.completeRequest(returningItems: nil)
    })
    present(alert, animated: true)
  }

  enum Taken {
    case copied(name: String, file: String, image: Bool)
    case tooBig
    case notFile
  }

  private static func file(_ p: NSItemProvider, into dir: URL, index: Int) async -> Taken {
    // 웹 주소·글은 파일이 아니다 — 받는 쪽 입력칸에 글로 넣는다.
    if p.hasItemConformingToTypeIdentifier(UTType.url.identifier) && !p.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
      return .notFile
    }
    if p.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) && p.registeredTypeIdentifiers.count == 1 {
      return .notFile
    }
    let image = p.hasItemConformingToTypeIdentifier(UTType.image.identifier)
    let type = image ? UTType.image.identifier
      : p.registeredTypeIdentifiers.first { UTType($0)?.conforms(to: .data) ?? false } ?? UTType.data.identifier
    let suggested = p.suggestedName
    return await withCheckedContinuation { done in
      // 넘겨받은 파일 주소는 이 처리기 안에서만 살아 있다 — 안에서 복사한다.
      _ = p.loadFileRepresentation(forTypeIdentifier: type) { url, _ in
        guard let url else { return done.resume(returning: .notFile) }
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        if size > fileLimit { return done.resume(returning: .tooBig) }
        var name = url.lastPathComponent
        if let suggested, !suggested.isEmpty, !name.contains(suggested) {
          let ext = url.pathExtension
          name = ext.isEmpty || suggested.hasSuffix(".\(ext)") ? suggested : "\(suggested).\(ext)"
        }
        let file = "\(index)-\(name.replacingOccurrences(of: "/", with: "_"))"
        guard (try? FileManager.default.copyItem(at: url, to: dir.appendingPathComponent(file))) != nil else {
          return done.resume(returning: .notFile)
        }
        done.resume(returning: .copied(name: name, file: file, image: image))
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
