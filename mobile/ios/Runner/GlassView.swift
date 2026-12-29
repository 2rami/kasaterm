import Flutter
import UIKit

/// iOS 26 의 시스템 유리 한 장. 뒤의 Flutter 화면을 굴절해 비추고, 글과 단추는 Flutter 가 그 위에 그린다.
/// 다트(`glass.dart`)가 버전을 보고 부르므로 그 아래 버전에서는 만들어지지 않는다.
final class GlassViewFactory: NSObject, FlutterPlatformViewFactory {
  func createArgsCodec() -> FlutterMessageCodec & NSObjectProtocol {
    FlutterStandardMessageCodec.sharedInstance()
  }

  func create(withFrame frame: CGRect, viewIdentifier viewId: Int64, arguments args: Any?) -> FlutterPlatformView {
    GlassPlatformView(args as? [String: Any] ?? [:])
  }
}

private final class GlassPlatformView: NSObject, FlutterPlatformView {
  private let glass = UIVisualEffectView()

  init(_ args: [String: Any]) {
    super.init()
    glass.isUserInteractionEnabled = false
    glass.overrideUserInterfaceStyle = args["dark"] as? Bool == true ? .dark : .light
    guard #available(iOS 26.0, *) else { return }
    let effect = UIGlassEffect(style: args["clear"] as? Bool == true ? .clear : .regular)
    if let tint = args["tint"] as? Int {
      effect.tintColor = UIColor(
        red: CGFloat((tint >> 16) & 0xff) / 255, green: CGFloat((tint >> 8) & 0xff) / 255,
        blue: CGFloat(tint & 0xff) / 255, alpha: CGFloat((tint >> 24) & 0xff) / 255)
    }
    glass.cornerConfiguration = .corners(radius: .fixed(args["radius"] as? Double ?? 0))
    glass.effect = effect
  }

  func view() -> UIView { glass }
}
