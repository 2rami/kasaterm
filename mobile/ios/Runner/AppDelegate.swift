import AuthenticationServices
import Flutter
import LocalAuthentication
import Network
import UIKit
import UniformTypeIdentifiers
import QuickLook
import UserNotifications
import os

/// 푸시(APNs) 다리. 다트가 `request` 를 부르면 권한을 묻고 애플에 등록하고, 토큰이
/// 오면 `onToken` 으로 넘긴다(다트가 카사텀 서버에 맡긴다). 알림을 눌러 앱이 뜨면
/// `onTap` 으로 payload(machine·pane)를 넘겨 그 학생 화면을 연다 — 앱이 죽어 있다
/// 켜진 경우는 다트가 아직 없으므로 `pending` 에 두었다가 `pending` 호출 때 준다.
@main
@objc class AppDelegate: FlutterAppDelegate, FlutterImplicitEngineDelegate {
  private let filePreview = ResultFilePreview()
  private let attachments = AttachmentBridge()
  private var channel: FlutterMethodChannel?
  private var a11yChannel: FlutterMethodChannel?
  private var screenVideo: ScreenVideoPlugin?
  private var pendingTap: [String: Any]?
  private var lastToken: String?
  private static let readNotificationsKey = "kasaReadNotifications"
  private var pushEnabled = UserDefaults.standard.bool(forKey: "kasaLegacyPushEnabled")
  private var webAuth: ASWebAuthenticationSession?
  private var webAuthGen = 0
  private var backgroundChannel: FlutterMethodChannel?
  private var graceTask: UIBackgroundTaskIdentifier = .invalid
  private var networkChannel: FlutterMethodChannel?
  private let pathMonitor = NWPathMonitor()
  /// 지난번에 본 망의 모양(상태·인터페이스). 처음 한 번은 지금 상태를 알릴 뿐이라 비교할 것이 없다.
  private var lastPath: String?
  /// 설치에 앞자리를 내주는 중 — 뒤로 간 앱이 시간을 더 받아 살아 있으면 설치가 그만큼 밀릴 수 있다.
  private var leavingForInstall = false
  /// 새 버전 설치 뒤 「눌러서 열기」 알림. 새 버전이 켜지면 거둔다.
  private static let releaseNotice = "kasa.release.open"

  override func application(
    _ application: UIApplication,
    didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?
  ) -> Bool {
    UNUserNotificationCenter.current().delegate = self
    UNUserNotificationCenter.current().removePendingNotificationRequests(withIdentifiers: [Self.releaseNotice])
    UNUserNotificationCenter.current().removeDeliveredNotifications(withIdentifiers: [Self.releaseNotice])
    ReleaseTrail.launched()
    if let remote = launchOptions?[.remoteNotification] as? [AnyHashable: Any] {
      pendingTap = Self.payload(remote)
    }
    return super.application(application, didFinishLaunchingWithOptions: launchOptions)
  }

  private func endGrace() {
    guard graceTask != .invalid else { return }
    UIApplication.shared.endBackgroundTask(graceTask)
    graceTask = .invalid
  }

  func didInitializeImplicitFlutterEngine(_ engineBridge: FlutterImplicitEngineBridge) {
    GeneratedPluginRegistrant.register(with: engineBridge.pluginRegistry)
    if let registrar = engineBridge.pluginRegistry.registrar(forPlugin: "ScreenVideo") {
      screenVideo = ScreenVideoPlugin(registrar: registrar)
    }
    let messenger = engineBridge.applicationRegistrar.messenger()
    let icons = FlutterMethodChannel(name: "kasaterm/app_icon", binaryMessenger: messenger)
    icons.setMethodCallHandler { call, result in
      guard call.method == "set", let key = call.arguments as? String else {
        return result(FlutterMethodNotImplemented)
      }
      DispatchQueue.main.async {
        let app = UIApplication.shared
        let name = key == "original" ? nil : "AppIcon-\(key)"
        if app.alternateIconName == name { return result(nil) }
        guard app.applicationState == .active, app.supportsAlternateIcons else {
          return result(FlutterError(code: "icon_unavailable", message: "앱 아이콘을 바꿀 수 없어요.", details: nil))
        }
        // UIKit presents its own confirmation notice when the alternate icon changes.
        app.setAlternateIconName(name) { error in
          DispatchQueue.main.async {
            if let error {
              result(FlutterError(code: "icon_failed", message: error.localizedDescription, details: nil))
            } else {
              result(nil)
            }
          }
        }
      }
    }
    let files = FlutterMethodChannel(name: "kasaterm/file_preview", binaryMessenger: messenger)
    files.setMethodCallHandler { [weak self] call, result in
      // 대화 미디어 카드가 앱 안 플레이어로 못 튼 파일 — 이미 받아 둔 캐시 파일을 복사 없이 연다.
      if call.method == "previewPath", let self,
         let args = call.arguments as? [String: Any],
         let path = args["path"] as? String {
        self.filePreview.open(cached: URL(fileURLWithPath: path), result: result)
        return
      }
      // 대화 카드의 저장 — 다트가 다 받아 대조한 파일을 공유 시트로 넘긴다(lib/inline_save.dart).
      if call.method == "share",
         let args = call.arguments as? [String: Any],
         let path = args["path"] as? String {
        var anchor: CGRect?
        if let x = args["x"] as? Double, let y = args["y"] as? Double,
           let w = args["w"] as? Double, let h = args["h"] as? Double {
          anchor = CGRect(x: x, y: y, width: w, height: h)
        }
        ResultFileShare.present(
          file: URL(fileURLWithPath: path),
          owned: args["owned"] as? Bool ?? false,
          anchor: anchor,
          result: result
        )
        return
      }
      guard call.method == "preview", let self,
            let args = call.arguments as? [String: Any],
            let name = args["name"] as? String,
            let bytes = args["bytes"] as? FlutterStandardTypedData else {
        result(FlutterMethodNotImplemented)
        return
      }
      self.filePreview.open(name: name, data: bytes.data, result: result)
    }
    FlutterMethodChannel(name: "kasaterm/widget", binaryMessenger: messenger).setMethodCallHandler(WidgetBridge.handle)
    let attach = FlutterMethodChannel(name: "kasaterm/attach", binaryMessenger: messenger)
    attach.setMethodCallHandler { [weak self] call, result in
      guard let self else { return result(nil) }
      switch call.method {
      case "pickFiles":
        self.attachments.pick(from: self.window?.rootViewController, result: result)
      case "takeShared":
        let id = (call.arguments as? [String: Any])?["id"] as? String ?? ""
        result(AttachmentBridge.takeShared(id: id))
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    // 「투명도 줄이기」는 플러터가 안 알려 준다 — 날씨가 이 값을 보고 꺼진다(docs/weather.md 접근성).
    let a11y = FlutterMethodChannel(name: "kasaterm/a11y", binaryMessenger: messenger)
    a11yChannel = a11y
    a11y.setMethodCallHandler { call, result in
      if call.method == "reduceTransparency" {
        result(UIAccessibility.isReduceTransparencyEnabled)
      } else {
        result(FlutterMethodNotImplemented)
      }
    }
    NotificationCenter.default.addObserver(
      forName: UIAccessibility.reduceTransparencyStatusDidChangeNotification, object: nil, queue: .main
    ) { [weak self] _ in
      self?.a11yChannel?.invokeMethod("reduceTransparency", arguments: UIAccessibility.isReduceTransparencyEnabled)
    }
    // 다른 앱에 다녀오는 동안 연결을 살려 둘 시간을 받는다(다트 `background_grace.dart`). 시간이 다 되면 다트가 닫는다.
    let background = FlutterMethodChannel(name: "kasaterm/background", binaryMessenger: messenger)
    backgroundChannel = background
    background.setMethodCallHandler { [weak self] call, result in
      guard let self else { return result(nil) }
      switch call.method {
      case "begin":
        if !self.leavingForInstall && self.graceTask == .invalid {
          self.graceTask = UIApplication.shared.beginBackgroundTask(withName: "kasaterm.grace") { [weak self] in
            self?.backgroundChannel?.invokeMethod("expired", arguments: nil)
            self?.endGrace()
          }
        }
        result(self.graceTask != .invalid)
      case "end":
        self.leavingForInstall = false
        self.endGrace()
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    // 앱을 켠 채 망이 바뀐 순간(다트 `network_watch.dart`). 돌아올 때만 길을 다시 찾으면 옛 망의 직통 입구가
    // 요청과 소켓을 삼킨다. 새 망이 쓸 수 있게 됐을 때만 알린다 — 끊긴 동안 다시 붙어 봐야 헛돈다.
    networkChannel = FlutterMethodChannel(name: "kasaterm/network", binaryMessenger: messenger)
    pathMonitor.pathUpdateHandler = { [weak self] path in
      let shape = "\(path.status)|" + path.availableInterfaces.map { $0.name }.joined(separator: ",")
      let usable = path.status == .satisfied
      DispatchQueue.main.async {
        guard let self else { return }
        let last = self.lastPath
        self.lastPath = shape
        if let last, last != shape, usable {
          self.networkChannel?.invokeMethod("changed", arguments: nil)
        }
      }
    }
    pathMonitor.start(queue: DispatchQueue(label: "kasaterm.network"))
    // 새 버전 설치(다트 `installRelease`). 앞에 떠 있는 앱은 iOS 가 갈아 끼우지 않아 홈으로 비켜서야 설치가 시작되고,
    // 설치된 앱을 스스로 켤 수는 없어 알림을 남긴다. 비켜서는 공개 API 가 없어 suspend 를 보낸다 — App Store 버전이 아니다.
    // suspend 가 먹지 않는 iOS 면 사파리로 설치 화면을 연다(공개 API 로 앞자리를 내주는 길).
    let release = FlutterMethodChannel(name: "kasaterm/release", binaryMessenger: messenger)
    release.setMethodCallHandler { [weak self] call, result in
      let args = call.arguments as? [String: Any] ?? [:]
      switch call.method {
      case "log":
        ReleaseTrail.add(args["line"] as? String ?? "")
        result(nil)
      case "arm":
        ReleaseTrail.arm()
        result(nil)
      case "trail":
        result(ReleaseTrail.lines)
      case "stepAside":
        self?.stepAside(args)
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    // 계정 로그인 시스템 창. 관문이 kasaterm:// 로 돌려보낸 주소(일회용 code)를 다트에 준다 — 확인 코드 입력이 없다.
    let auth = FlutterMethodChannel(name: "kasaterm/web_auth", binaryMessenger: messenger)
    auth.setMethodCallHandler { [weak self] call, result in
      // 학생 로그인 돌아온 주소를 이 앱의 루프백에서 먼저 받았을 때 창을 거둔다 — 그 창의 처리기는 취소(nil)로 답한다.
      if call.method == "cancel" {
        self?.webAuth?.cancel()
        result(nil)
        return
      }
      guard call.method == "authenticate", let self,
            let args = call.arguments as? [String: String],
            let url = args["url"].flatMap(URL.init(string:)),
            let scheme = args["scheme"]
      else {
        result(FlutterMethodNotImplemented)
        return
      }
      self.webAuth?.cancel()
      self.webAuthGen += 1
      let gen = self.webAuthGen
      let session = ASWebAuthenticationSession(url: url, callbackURLScheme: scheme) { [weak self] back, error in
        DispatchQueue.main.async {
          // 앞 창을 거둔 처리기가 늦게 와도 새로 연 창을 놓지 않는다.
          if let self, self.webAuthGen == gen { self.webAuth = nil }
          if let back {
            result(back.absoluteString)
          } else if (error as? ASWebAuthenticationSessionError)?.code == .canceledLogin {
            result(nil)
          } else {
            result(FlutterError(code: "web_auth", message: error?.localizedDescription, details: nil))
          }
        }
      }
      session.presentationContextProvider = self
      // Safari 의 Google·GitHub 로그인을 그대로 쓴다 — 매번 다시 로그인하지 않게.
      session.prefersEphemeralWebBrowserSession = false
      self.webAuth = session
      if !session.start() {
        self.webAuth = nil
        result(FlutterError(code: "web_auth", message: "start failed", details: nil))
      }
    }
    // 키체인 비밀 요청 승인 열쇠(docs/secret-faceid-approval.md). 다트는 공개키와 서명만 받는다.
    let secureKey = FlutterMethodChannel(name: "kasaterm/secure_key", binaryMessenger: messenger)
    secureKey.setMethodCallHandler { call, result in
      let args = call.arguments as? [String: Any] ?? [:]
      switch call.method {
      case "publicKey":
        result(ApprovalKey.find().flatMap(ApprovalKey.publicKey))
      case "create":
        do {
          result(try ApprovalKey.create())
        } catch {
          result(FlutterError(code: "create_failed", message: error.localizedDescription, details: nil))
        }
      case "delete":
        ApprovalKey.delete()
        result(nil)
      case "sign":
        guard let text = args["message"] as? String, let message = Data(base64Encoded: text),
              let reason = args["reason"] as? String
        else { return result(FlutterError(code: "bad_args", message: nil, details: nil)) }
        ApprovalKey.sign(message: message, reason: reason) { outcome in
          DispatchQueue.main.async {
            switch outcome {
            case .success(let signature): result(signature)
            case .failure(let error): result(FlutterError(code: "sign_failed", message: error.localizedDescription, details: nil))
            }
          }
        }
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    let ch = FlutterMethodChannel(name: "kasaterm/push", binaryMessenger: messenger)
    channel = ch
    ch.setMethodCallHandler { [weak self] call, result in
      guard let self else { return }
      switch call.method {
      case "request":
        self.pushEnabled = true
        UserDefaults.standard.set(true, forKey: "kasaLegacyPushEnabled")
        self.requestPush()
        result(nil)
      case "suspend":
        self.pushEnabled = false
        UserDefaults.standard.set(false, forKey: "kasaLegacyPushEnabled")
        self.pendingTap = nil
        UIApplication.shared.unregisterForRemoteNotifications()
        result(nil)
      case "pending":
        let tap = self.pendingTap
        self.pendingTap = nil
        result(tap)
      case "token":
        result(self.lastToken.map { ["token": $0, "env": Self.env] })
      case "withdraw":
        let args = call.arguments as? [AnyHashable: Any] ?? [:]
        self.withdraw(args) { _ in result(nil) }
      // 설정 「알림」 — 이 폰이 알림을 받는지. 껐으면 iOS 설정의 이 앱 알림 화면으로 보낸다.
      case "permission":
        UNUserNotificationCenter.current().getNotificationSettings { settings in
          let state: String
          switch settings.authorizationStatus {
          case .authorized, .provisional, .ephemeral: state = "on"
          case .denied: state = "off"
          default: state = "unasked"
          }
          DispatchQueue.main.async {
            result([
              "state": state,
              "sound": settings.soundSetting == .enabled,
              "badge": settings.badgeSetting == .enabled,
            ])
          }
        }
      case "openSettings":
        let page: String
        if #available(iOS 16.0, *) {
          page = UIApplication.openNotificationSettingsURLString
        } else {
          page = UIApplication.openSettingsURLString
        }
        if let url = URL(string: page) {
          UIApplication.shared.open(url)
        }
        result(nil)
      case "deliveredMachines":
        UNUserNotificationCenter.current().getDeliveredNotifications { delivered in
          let machines = Set(delivered.compactMap { notification -> String? in
            let info = notification.request.content.userInfo
            return Self.noteID(info).map { _ in Self.notificationMachine(info) }
          })
          DispatchQueue.main.async { result(machines.sorted()) }
        }
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }

  private func requestPush() {
    let center = UNUserNotificationCenter.current()
    center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
      guard granted else { return }
      DispatchQueue.main.async {
        guard self.pushEnabled else { return }
        UIApplication.shared.registerForRemoteNotifications()
      }
    }
  }

  /// 샌드박스(dev)인지 본 서버(prod)인지 — 서버가 갈라 쏜다. 빌드 모드가 아니라
  /// 서명 프로필의 `aps-environment` 가 정한다: `phone.sh` 는 release 로 굽지만
  /// Apple Development 로 서명해 토큰이 샌드박스 것이 된다(2026-09-17, 「prod」라
  /// 등록돼 본 서버가 BadDeviceToken 으로 지워 버렸다). 앱스토어 버전은 프로필이 없다.
  private static var env: String {
    guard let url = Bundle.main.url(forResource: "embedded", withExtension: "mobileprovision"),
      let data = try? Data(contentsOf: url),
      let text = String(data: data, encoding: .isoLatin1),
      let key = text.range(of: "<key>aps-environment</key>"),
      let open = text.range(of: "<string>", range: key.upperBound..<text.endIndex),
      let close = text.range(of: "</string>", range: open.upperBound..<text.endIndex)
    else {
      return "prod"
    }
    return text[open.upperBound..<close.lowerBound] == "development" ? "dev" : "prod"
  }

  override func application(
    _ application: UIApplication,
    didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data
  ) {
    guard pushEnabled else { return }
    let token = deviceToken.map { String(format: "%02x", $0) }.joined()
    lastToken = token
    channel?.invokeMethod("onToken", arguments: ["token": token, "env": Self.env])
  }

  override func application(
    _ application: UIApplication,
    didFailToRegisterForRemoteNotificationsWithError error: Error
  ) {
    channel?.invokeMethod("onTokenError", arguments: error.localizedDescription)
  }

  private static func payload(_ info: [AnyHashable: Any]) -> [String: Any] {
    var out: [String: Any] = [:]
    for key in ["machine", "pane", "kind", "approval", "url"] {
      if let v = info[key] as? String { out[key] = v }
    }
    out["note_id"] = noteID(info)
    return out
  }

  private static func notificationMachine(_ info: [AnyHashable: Any]) -> String {
    info["machine"] as? String ?? ""
  }

  private static func noteID(_ info: [AnyHashable: Any]) -> Int? {
    if let id = info["note_id"] as? Int, id > 0 { return id }
    if let collapse = info["collapse"] as? String,
      let marker = collapse.range(of: "-note-", options: .backwards),
      let id = Int(collapse[marker.upperBound...]), id > 0 { return id }
    return nil
  }

  private func withdraw(_ info: [AnyHashable: Any], completion: @escaping (Bool) -> Void) {
    let machine = Self.notificationMachine(info)
    let ids = Set(info["read_ids"] as? [Int] ?? [])
    guard !ids.isEmpty else { completion(false); return }
    var read = UserDefaults.standard.dictionary(forKey: Self.readNotificationsKey) as? [String: [Int]] ?? [:]
    let known = Set(read[machine] ?? [])
    read[machine] = Array(known.union(ids).sorted().suffix(200))
    UserDefaults.standard.set(read, forKey: Self.readNotificationsKey)
    let center = UNUserNotificationCenter.current()
    center.getDeliveredNotifications { delivered in
      let removed = delivered.filter {
        let data = $0.request.content.userInfo
        return Self.notificationMachine(data) == machine && Self.noteID(data).map(ids.contains) == true
      }.map { $0.request.identifier }
      center.removeDeliveredNotifications(withIdentifiers: removed)
      let remaining = delivered.filter {
        Self.noteID($0.request.content.userInfo) != nil && !removed.contains($0.request.identifier)
      }.count
      DispatchQueue.main.async {
        if #available(iOS 16.0, *) {
          center.setBadgeCount(remaining) { _ in completion(!removed.isEmpty) }
        } else {
          UIApplication.shared.applicationIconBadgeNumber = remaining
          completion(!removed.isEmpty)
        }
      }
    }
  }

  override func responds(to selector: Selector!) -> Bool {
    // Flutter only advertises the background notification callback when a plugin supplies it.
    if selector == NSSelectorFromString("application:didReceiveRemoteNotification:fetchCompletionHandler:") {
      return true
    }
    return super.responds(to: selector)
  }

  override func application(
    _ application: UIApplication,
    didReceiveRemoteNotification userInfo: [AnyHashable: Any],
    fetchCompletionHandler completionHandler: @escaping (UIBackgroundFetchResult) -> Void
  ) {
    if userInfo["kind"] as? String == "notification:read" {
      withdraw(userInfo) { changed in completionHandler(changed ? .newData : .noData) }
      return
    }
    let info = Self.payload(userInfo)
    guard pushEnabled, let ch = channel, info["pane"] != nil, info["kind"] as? String != "approval" else {
      super.application(application, didReceiveRemoteNotification: userInfo, fetchCompletionHandler: completionHandler)
      return
    }
    // 학생 알림이 닿은 순간 그 칸 대화를 받아 둔다 — 눌러 들어가면 바로 보이게. `content-available` 이 있으면 iOS 가
    // 뒤에 있는 앱도 잠깐 깨워 여기로 온다. 30초를 넘기면 iOS 가 앱을 벌하니 25초에 스스로 끝낸다.
    var finished = false
    let finish = { (result: UIBackgroundFetchResult) in
      guard !finished else { return }
      finished = true
      completionHandler(result)
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 25) { finish(.failed) }
    ch.invokeMethod("onPush", arguments: info) { reply in
      finish((reply as? Bool) == true ? .newData : .noData)
    }
  }

  // 앱이 앞에 떠 있어도 배너·소리를 낸다 — 다른 학생 화면을 보는 중일 수 있다.
  override func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    willPresent notification: UNNotification,
    withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
  ) {
    // 원격 승인은 앱이 제 띠를 세운다 — 앞에 떠 있을 때 시스템 배너까지 내면 같은 요청이 두 번 보인다.
    let info = notification.request.content.userInfo
    let kind = info["kind"] as? String
    if let id = Self.noteID(info),
      let read = UserDefaults.standard.dictionary(forKey: Self.readNotificationsKey) as? [String: [Int]],
      read[Self.notificationMachine(info)]?.contains(id) == true {
      completionHandler([])
      return
    }
    if notification.request.identifier == Self.releaseNotice {
      completionHandler([])
      return
    }
    if kind == "approval" {
      completionHandler(pushEnabled ? [.list] : [])
      return
    }
    // `content-available` 없는 옛 관문 알림도 앞에 있을 때는 받아 둔다. 둘 다 오면 Dart 가 하나로 합친다.
    let pushed = Self.payload(info)
    if pushEnabled, pushed["pane"] != nil {
      channel?.invokeMethod("onPush", arguments: pushed)
    }
    completionHandler(pushEnabled ? [.banner, .list, .sound] : [])
  }

  override func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    guard pushEnabled, response.notification.request.identifier != Self.releaseNotice else {
      completionHandler()
      return
    }
    let info = response.notification.request.content.userInfo
    if let id = Self.noteID(info) {
      withdraw(["machine": Self.notificationMachine(info), "read_ids": [id]]) { _ in }
    } else {
      center.removeDeliveredNotifications(withIdentifiers: [response.notification.request.identifier])
    }
    let tap = Self.payload(info)
    if let ch = channel {
      ch.invokeMethod("onTap", arguments: tap)
    } else {
      pendingTap = tap
    }
    completionHandler()
  }
}

extension AppDelegate {
  fileprivate func stepAside(_ args: [String: Any]) {
    ReleaseTrail.add("비켜서기 요청")
    leavingForInstall = true
    endGrace()
    let content = UNMutableNotificationContent()
    content.title = args["title"] as? String ?? ""
    content.body = args["body"] as? String ?? ""
    content.sound = .default
    let after = max(5, (args["after"] as? NSNumber)?.doubleValue ?? 45)
    let request = UNNotificationRequest(
      identifier: Self.releaseNotice, content: content,
      trigger: UNTimeIntervalNotificationTrigger(timeInterval: after, repeats: false))
    let page = (args["page"] as? String).flatMap(URL.init(string:))
    let center = UNUserNotificationCenter.current()
    center.requestAuthorization(options: [.alert, .sound]) { granted, _ in
      center.add(request) { error in
        ReleaseTrail.add("열기 알림 \(error == nil ? "걸음" : "실패 \(error!.localizedDescription)") · 권한 \(granted)")
        DispatchQueue.main.async { self.leaveForeground(page) }
      }
    }
  }

  private func leaveForeground(_ page: URL?) {
    let app = UIApplication.shared
    let suspend = NSSelectorFromString("suspend")
    if app.responds(to: suspend) {
      ReleaseTrail.add("suspend 보냄 · 앱 \(ReleaseTrail.state(app.applicationState))")
      app.perform(suspend)
    } else {
      ReleaseTrail.add("suspend 없음")
    }
    // 비켜섰으면 이 블록은 앱이 뒤로 간 채로 돌거나(상태 background) 아예 돌지 않는다.
    DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) {
      let state = app.applicationState
      ReleaseTrail.add("1.2초 뒤 앱 \(ReleaseTrail.state(state))")
      guard state == .active, let page else { return }
      app.open(page) { ok in ReleaseTrail.add("사파리로 설치 화면 열기 → \(ok)") }
    }
  }
}

/// 새 버전 설치가 실기에서 어디까지 갔는지 남기는 기록(10-07: 앱이 비켜서지 않았는데 가상 아이폰은 Ad Hoc 설치를 못
/// 재현한다). [설치]를 누른 뒤 10분 동안만 앱 상태 바뀜까지 적고, 버전이 바뀌어 켜지면 그 사실과 걸린 시간을 적는다.
/// 설정 「지난 설치 기록」이 보여 주고, 같은 줄이 통합 로그(subsystem 번들 id, category release)에도 간다.
enum ReleaseTrail {
  private static let key = "kasaReleaseTrail"
  private static let armedKey = "kasaReleaseArmedAt"
  private static let buildKey = "kasaReleaseLastBuild"
  private static let keep = 120
  private static let window: TimeInterval = 600
  private static let log = Logger(subsystem: Bundle.main.bundleIdentifier ?? "kasaterm", category: "release")
  private static var observing = false
  private static let stamp: DateFormatter = {
    let f = DateFormatter()
    f.locale = Locale(identifier: "en_US_POSIX")
    f.dateFormat = "MM-dd HH:mm:ss.SSS"
    return f
  }()

  static var build: String { Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "?" }
  static var lines: [String] { UserDefaults.standard.stringArray(forKey: key) ?? [] }

  static func add(_ line: String) {
    let entry = "\(stamp.string(from: Date())) [\(build)] \(line)"
    log.notice("\(entry, privacy: .public)")
    var all = lines
    all.append(entry)
    UserDefaults.standard.set(Array(all.suffix(keep)), forKey: key)
  }

  static func arm() {
    UserDefaults.standard.set(Date().timeIntervalSince1970, forKey: armedKey)
    watchScenes()
  }

  private static var armedAt: TimeInterval? {
    let t = UserDefaults.standard.double(forKey: armedKey)
    return t > 0 && Date().timeIntervalSince1970 - t < window ? t : nil
  }

  static func launched() {
    let before = UserDefaults.standard.string(forKey: buildKey)
    UserDefaults.standard.set(build, forKey: buildKey)
    if let before, before != build {
      let since = armedAt.map { " · [설치] 누른 지 \(Int(Date().timeIntervalSince1970 - $0))초" } ?? " · 앱 안 [설치]를 거치지 않음"
      add("새 버전으로 켜짐 \(before) → \(build)\(since)")
      UserDefaults.standard.removeObject(forKey: armedKey)
    } else if armedAt != nil {
      add("같은 버전으로 다시 켜짐")
      watchScenes()
    }
  }

  static func state(_ s: UIApplication.State) -> String {
    switch s {
    case .active: return "active"
    case .inactive: return "inactive"
    case .background: return "background"
    @unknown default: return "unknown"
    }
  }

  /// 다트가 보는 상태는 엔진을 한 번 거친 것이라, 시스템이 실제로 보낸 알림을 따로 적는다.
  private static func watchScenes() {
    guard !observing else { return }
    observing = true
    let names: [(Notification.Name, String)] = [
      (UIScene.willDeactivateNotification, "scene 비활성"),
      (UIScene.didActivateNotification, "scene 활성"),
      (UIScene.didEnterBackgroundNotification, "scene 뒤로"),
      (UIScene.willEnterForegroundNotification, "scene 앞으로"),
    ]
    for (name, label) in names {
      NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { _ in
        if armedAt != nil { add(label) }
      }
    }
  }
}

extension AppDelegate: ASWebAuthenticationPresentationContextProviding {
  func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    return windows.first(where: \.isKeyWindow) ?? windows.first ?? ASPresentationAnchor()
  }
}

/// 승인 열쇠 — Secure Enclave 의 P-256 개인 키. 폰 밖으로 안 나가고, Face ID 가 그 자리에서 풀어야만 서명한다.
/// 생체 정보가 바뀌면(`.biometryCurrentSet`) 키가 무효가 되어 다시 만들어야 한다.
enum ApprovalKey {
  private static let tag = Data("kasaterm.approval.key".utf8)

  static func find(context: LAContext? = nil) -> SecKey? {
    var query: [String: Any] = [
      kSecClass as String: kSecClassKey,
      kSecAttrApplicationTag as String: tag,
      kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
      kSecReturnRef as String: true,
    ]
    if let context { query[kSecUseAuthenticationContext as String] = context }
    var item: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let item else { return nil }
    return (item as! SecKey)
  }

  static func publicKey(_ key: SecKey) -> String? {
    guard let pub = SecKeyCopyPublicKey(key), let data = SecKeyCopyExternalRepresentation(pub, nil) as Data? else { return nil }
    return data.base64EncodedString()
  }

  static func delete() {
    SecItemDelete([kSecClass as String: kSecClassKey, kSecAttrApplicationTag as String: tag] as CFDictionary)
  }

  static func create() throws -> String {
    delete()
    var error: Unmanaged<CFError>?
    #if targetEnvironment(simulator)
    // 가상 아이폰에는 Secure Enclave 가 없다 — 검증 리그용 시험 키. 이 갈래는 실기 버전에 컴파일되지 않는다.
    let flags: SecAccessControlCreateFlags = []
    #else
    let flags: SecAccessControlCreateFlags = [.privateKeyUsage, .biometryCurrentSet]
    #endif
    guard let access = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenUnlockedThisDeviceOnly, flags, &error) else {
      throw error!.takeRetainedValue() as Error
    }
    var attrs: [String: Any] = [
      kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
      kSecAttrKeySizeInBits as String: 256,
      kSecPrivateKeyAttrs as String: [
        kSecAttrIsPermanent as String: true,
        kSecAttrApplicationTag as String: tag,
        kSecAttrAccessControl as String: access,
      ] as [String: Any],
    ]
    #if !targetEnvironment(simulator)
    attrs[kSecAttrTokenID as String] = kSecAttrTokenIDSecureEnclave
    #endif
    guard let key = SecKeyCreateRandomKey(attrs as CFDictionary, &error), let pub = publicKey(key) else {
      throw error?.takeRetainedValue() as Error? ?? NSError(domain: "kasaterm.approval", code: 1)
    }
    return pub
  }

  /// 사람이 취소하면 `nil`. 서명은 DER(X9.62) ECDSA P-256/SHA-256 — 관문·맥의 `ring` 이 그대로 읽는다.
  static func sign(message: Data, reason: String, done: @escaping (Result<String?, Error>) -> Void) {
    let context = LAContext()
    context.localizedReason = reason
    context.localizedCancelTitle = "취소"
    func signNow() {
      guard let key = find(context: context) else {
        return done(.failure(NSError(domain: "kasaterm.approval", code: 2, userInfo: [NSLocalizedDescriptionKey: "no_key"])))
      }
      var error: Unmanaged<CFError>?
      guard let signature = SecKeyCreateSignature(key, .ecdsaSignatureMessageX962SHA256, message as CFData, &error) as Data? else {
        let failure = error?.takeRetainedValue() as Error? ?? NSError(domain: "kasaterm.approval", code: 3)
        let code = (failure as NSError).code
        // 사람이 취소(LAError.userCancel·appCancel·systemCancel, errSecUserCanceled)면 아무것도 안 보낸다.
        if [-2, -4, -9, -128].contains(code) { return done(.success(nil)) }
        return done(.failure(failure))
      }
      done(.success(signature.base64EncodedString()))
    }
    #if targetEnvironment(simulator)
    // 시험 키는 Face ID 에 묶이지 않으니 서명 전에 Face ID 를 직접 묻는다(Features → Face ID 로 흉내).
    context.evaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, localizedReason: reason) { ok, _ in
      if ok { signNow() } else { done(.success(nil)) }
    }
    #else
    DispatchQueue.global(qos: .userInitiated).async { signNow() }
    #endif
  }
}


private final class ResultFilePreview: NSObject, QLPreviewControllerDataSource, QLPreviewControllerDelegate {
  private var file: URL?
  private var directory: URL?
  private weak var controller: QLPreviewController?

  func open(name: String, data: Data, result: @escaping FlutterResult) {
    guard data.count <= 32 * 1024 * 1024 else {
      result(FlutterError(code: "file_size", message: "파일이 너무 커요", details: nil))
      return
    }
    let leaf = URL(fileURLWithPath: name).lastPathComponent
    let safeName = leaf.isEmpty || leaf == "." || leaf == ".." ? "file" : leaf
    DispatchQueue.global(qos: .userInitiated).async {
      let dir = FileManager.default.temporaryDirectory.appendingPathComponent("kasa-preview-" + UUID().uuidString, isDirectory: true)
      let url = dir.appendingPathComponent(safeName)
      do {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: false)
        try data.write(to: url, options: [.atomic, .completeFileProtectionUnlessOpen])
      } catch {
        try? FileManager.default.removeItem(at: dir)
        DispatchQueue.main.async { result(FlutterError(code: "file_write", message: "파일을 준비하지 못했어요", details: nil)) }
        return
      }
      DispatchQueue.main.async {
        guard QLPreviewController.canPreview(url as NSURL) else {
          try? FileManager.default.removeItem(at: dir)
          result(FlutterError(code: "file_type", message: "미리보기를 지원하지 않는 파일이에요", details: nil))
          return
        }
        let old = self.directory
        self.file = url
        self.directory = dir
        if let current = self.controller {
          current.reloadData()
        } else {
          let preview = QLPreviewController()
          preview.dataSource = self
          preview.delegate = self
          guard var front = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.windows.first(where: { $0.isKeyWindow }) }).first?.rootViewController else {
            try? FileManager.default.removeItem(at: dir)
            self.file = nil
            self.directory = nil
            result(FlutterError(code: "file_window", message: "미리보기를 열지 못했어요", details: nil))
            return
          }
          while let presented = front.presentedViewController { front = presented }
          self.controller = preview
          front.present(preview, animated: true)
        }
        if let old { try? FileManager.default.removeItem(at: old) }
        result(nil)
      }
    }
  }

  /// 앱 캐시 폴더 안의 파일만 연다. 이 파일은 캐시가 주인이라 닫아도 지우지 않는다(directory 를 비운다).
  func open(cached url: URL, result: @escaping FlutterResult) {
    let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0].resolvingSymlinksInPath().standardizedFileURL
    let file = url.resolvingSymlinksInPath().standardizedFileURL
    guard file.path.hasPrefix(caches.path + "/"), FileManager.default.fileExists(atPath: file.path) else {
      result(FlutterError(code: "file_path", message: "미리보기를 열지 못했어요", details: nil))
      return
    }
    guard QLPreviewController.canPreview(file as NSURL) else {
      result(FlutterError(code: "file_type", message: "미리보기를 지원하지 않는 파일이에요", details: nil))
      return
    }
    let old = directory
    self.file = file
    directory = nil
    if let current = controller {
      current.reloadData()
    } else {
      let preview = QLPreviewController()
      preview.dataSource = self
      preview.delegate = self
      guard var front = UIApplication.shared.connectedScenes.compactMap({ ($0 as? UIWindowScene)?.windows.first(where: { $0.isKeyWindow }) }).first?.rootViewController else {
        self.file = nil
        result(FlutterError(code: "file_window", message: "미리보기를 열지 못했어요", details: nil))
        return
      }
      while let presented = front.presentedViewController { front = presented }
      controller = preview
      front.present(preview, animated: true)
    }
    if let old { try? FileManager.default.removeItem(at: old) }
    result(nil)
  }

  func numberOfPreviewItems(in controller: QLPreviewController) -> Int { file == nil ? 0 : 1 }
  func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> QLPreviewItem { file! as NSURL }
  func previewControllerDidDismiss(_ controller: QLPreviewController) {
    if let directory { try? FileManager.default.removeItem(at: directory) }
    file = nil
    directory = nil
    self.controller = nil
  }
}

/// 입력줄의 파일 첨부와 공유 확장이 넘긴 것 꺼내기(`lib/attachments.dart`, docs/phone-attachments.md).
final class AttachmentBridge: NSObject, UIDocumentPickerDelegate {
  private var pending: FlutterResult?

  func pick(from host: UIViewController?, result: @escaping FlutterResult) {
    var top = host
    while let shown = top?.presentedViewController { top = shown }
    guard let top else { return result([]) }
    pending?([])
    pending = result
    // 사본으로 받는다 — 원본 주소는 권한 범위 밖이면 금세 못 읽는다.
    let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
    picker.allowsMultipleSelection = true
    picker.delegate = self
    top.present(picker, animated: true)
  }

  func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
    pending?(urls.map { ["name": $0.lastPathComponent, "path": $0.path] })
    pending = nil
  }

  func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
    pending?([])
    pending = nil
  }

  /// 공유 확장이 앱 그룹 `share/<id>/` 에 둔 것을 앱 임시 폴더로 옮겨 넘긴다. 하루 넘게 남은 다른 묶음은 버려진 것이라 지운다.
  static func takeShared(id: String) -> [String: Any]? {
    let fm = FileManager.default
    guard !id.isEmpty, !id.contains("/"),
          let root = fm.containerURL(forSecurityApplicationGroupIdentifier: "group.com.debimarlene.kasaterm")?
            .appendingPathComponent("share", isDirectory: true) else { return nil }
    for old in (try? fm.contentsOfDirectory(at: root, includingPropertiesForKeys: [.creationDateKey])) ?? [] {
      let made = (try? old.resourceValues(forKeys: [.creationDateKey]).creationDate) ?? .distantPast
      if old.lastPathComponent != id && made < Date(timeIntervalSinceNow: -86400) { try? fm.removeItem(at: old) }
    }
    let src = root.appendingPathComponent(id, isDirectory: true)
    let dir = fm.temporaryDirectory.appendingPathComponent("share-\(id)", isDirectory: true)
    try? fm.removeItem(at: dir)
    guard (try? fm.moveItem(at: src, to: dir)) != nil,
          let json = try? Data(contentsOf: dir.appendingPathComponent("manifest.json")),
          let manifest = try? JSONSerialization.jsonObject(with: json) as? [String: Any],
          manifest["id"] as? String == id else { return nil }
    var files: [[String: Any]] = []
    for meta in manifest["files"] as? [[String: Any]] ?? [] {
      guard let file = meta["file"] as? String, !file.contains("/") else { continue }
      let url = dir.appendingPathComponent(file)
      guard fm.fileExists(atPath: url.path) else { continue }
      let name = (meta["name"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? file
      files.append(["name": name, "path": url.path, "image": meta["image"] as? Bool ?? false])
    }
    return ["text": manifest["text"] as? String ?? "", "files": files]
  }
}

/// 대화 카드 결과물을 iOS 공유 시트로 넘긴다. 시트의 「비디오 저장」「이미지 저장」이 사진 앱(Info.plist
/// `NSPhotoLibraryAddUsageDescription`), 「파일에 저장」이 파일 앱이다. 결과는 시트가 끝날 때 한 번 —
/// `completed`·`activity`·`error`. [owned] 면 그때 파일의 폴더(저장하려고 받은 사본)를 지운다.
enum ResultFileShare {
  static func present(file url: URL, owned: Bool, anchor: CGRect?, result: @escaping FlutterResult) {
    let fm = FileManager.default
    let caches = fm.urls(for: .cachesDirectory, in: .userDomainMask)[0].resolvingSymlinksInPath().standardizedFileURL
    let file = url.resolvingSymlinksInPath().standardizedFileURL
    guard file.path.hasPrefix(caches.path + "/"), fm.fileExists(atPath: file.path) else {
      result(FlutterError(code: "file_path", message: "저장할 파일을 찾지 못했어요", details: nil))
      return
    }
    let folder = file.deletingLastPathComponent()
    // 사본 폴더만 지운다 — 재생 캐시의 완성본(owned=false)이나 캐시 뿌리를 지우지 않게 inline-save 아래인지 한 번 더 본다.
    let removable = owned && folder.deletingLastPathComponent().lastPathComponent == "inline-save"
    var finished = false
    func finish(_ reply: [String: Any]) {
      if finished { return }
      finished = true
      if removable { try? fm.removeItem(at: folder) }
      result(reply)
    }
    guard var front = UIApplication.shared.connectedScenes
      .compactMap({ ($0 as? UIWindowScene)?.windows.first(where: { $0.isKeyWindow }) }).first?.rootViewController else {
      if removable { try? fm.removeItem(at: folder) }
      result(FlutterError(code: "file_window", message: "저장할 곳을 고르는 창을 열지 못했어요", details: nil))
      return
    }
    while let shown = front.presentedViewController, !shown.isBeingDismissed { front = shown }
    let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
    if let popover = sheet.popoverPresentationController {
      popover.sourceView = front.view
      popover.sourceRect = anchor.flatMap { $0.isEmpty ? nil : $0 }
        ?? CGRect(x: front.view.bounds.midX, y: front.view.bounds.midY, width: 0, height: 0)
    }
    sheet.completionWithItemsHandler = { [weak sheet] activity, completed, _, error in
      let reply: [String: Any] = [
        "completed": completed,
        "activity": activity?.rawValue ?? NSNull(),
        "error": error?.localizedDescription ?? NSNull(),
      ]
      // iOS 13+ 는 고른 동작 안에서 취소하면 시트를 그대로 두고 다른 동작을 또 고르게 한다 — 그때 사본을 지우면
      // 다음 동작이 빈 파일을 받는다. 시트가 정말 닫혔을 때만 끝낸다.
      if activity != nil && !completed && error == nil {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
          if sheet?.view.window == nil { finish(reply) }
        }
        return
      }
      finish(reply)
    }
    front.present(sheet, animated: true)
  }
}
