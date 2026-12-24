import SwiftUI

#if canImport(UIKit)
  import UIKit
  typealias PlatformImage = UIImage
#else
  import AppKit
  typealias PlatformImage = NSImage
#endif

extension Image {
  /// 홈 화면 아이콘을 한 색으로 물들인 설정에서도 캐릭터는 제 색으로 — 물들이면 머리와 우산이 한 덩어리가 된다.
  @ViewBuilder func fullColour() -> some View {
    #if canImport(UIKit)
      if #available(iOS 18.0, *) { widgetAccentedRenderingMode(.fullColor) } else { self }
    #else
      self
    #endif
  }

  init?(file: URL?) {
    guard let file, let image = PlatformImage(contentsOfFile: file.path) else { return nil }
    #if canImport(UIKit)
      self.init(uiImage: image)
    #else
      self.init(nsImage: image)
    #endif
  }
}

/// 비 오는 저녁과 갠 낮. 앱의 물빛 어두운 바탕과 같은 결이고, 캐릭터의 연한 우산이 뜨도록 채도를 낮게 둔다.
struct Sky {
  let top: Color, bottom: Color, ground: Color, ink: Color, dim: Color, rain: Color, amber: Color

  static func of(_ scheme: ColorScheme) -> Sky {
    scheme == .dark
      ? Sky(top: Color(red: 0.075, green: 0.10, blue: 0.155), bottom: Color(red: 0.15, green: 0.20, blue: 0.30),
            ground: Color(red: 0.10, green: 0.135, blue: 0.205), ink: .white, dim: Color(white: 1, opacity: 0.62),
            rain: Color(red: 0.62, green: 0.76, blue: 0.96, opacity: 0.30), amber: Color(red: 1.0, green: 0.80, blue: 0.42))
      : Sky(top: Color(red: 0.80, green: 0.88, blue: 0.97), bottom: Color(red: 0.94, green: 0.965, blue: 0.99),
            ground: Color(red: 0.79, green: 0.86, blue: 0.94), ink: Color(red: 0.10, green: 0.17, blue: 0.30),
            dim: Color(red: 0.10, green: 0.17, blue: 0.30, opacity: 0.62), rain: Color(red: 0.36, green: 0.55, blue: 0.82, opacity: 0.30),
            amber: Color(red: 0.72, green: 0.42, blue: 0.0))
  }
}

/// 비스듬한 빗줄기와 젖은 길. 자리는 고정된 표라 새로 그릴 때마다 비가 튀지 않는다.
struct RainScene: View {
  let sky: Sky
  var wet = true

  var body: some View {
    Canvas { ctx, size in
      let road = size.height * 0.80
      ctx.fill(Path(CGRect(x: 0, y: road, width: size.width, height: size.height - road)), with: .color(sky.ground))
      guard wet else { return }
      var seed: UInt64 = 0x9E37_79B9
      func next() -> CGFloat {
        seed = seed &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
        return CGFloat((seed >> 33) % 1000) / 1000
      }
      for _ in 0..<Int(size.width * size.height / 760) {
        let x = next() * size.width, y = next() * road, l = 5 + next() * 9
        var p = Path()
        p.move(to: CGPoint(x: x, y: y))
        p.addLine(to: CGPoint(x: x - l * 0.22, y: min(y + l, road)))
        ctx.stroke(p, with: .color(sky.rain.opacity(0.45 + next() * 0.55)), style: StrokeStyle(lineWidth: 1, lineCap: .round))
      }
      for _ in 0..<Int(size.width / 26) {
        // 이름이 서는 아래쪽은 비워 둔다.
        let x = next() * size.width, y = road + 3 + next() * (size.height - road) * 0.32, w = 7 + next() * 10
        ctx.stroke(Path(ellipseIn: CGRect(x: x - w / 2, y: y, width: w, height: w * 0.28)), with: .color(sky.rain), lineWidth: 0.8)
      }
    }
    .background(LinearGradient(colors: [sky.top, sky.bottom], startPoint: .top, endPoint: .bottom))
  }
}

/// 우산 쓰고 걷는 캐릭터. 그림을 아직 못 받았으면 이름 첫 글자가 선다.
struct Walker: View {
  let pane: WidgetFeed.Pane
  let height: CGFloat
  let sky: Sky

  var body: some View {
    VStack(spacing: 0) {
      if let art = Image(file: WidgetFeed.art(pane.slug)) {
        art.resizable().interpolation(.high).fullColour().scaledToFit().frame(height: height)
          .background(alignment: .bottom) {
            Ellipse().fill(.black.opacity(0.22)).frame(width: height * 0.30, height: height * 0.05).offset(y: height * 0.018)
          }
      } else {
        Text(pane.name.prefix(1)).font(.system(size: height * 0.3, weight: .semibold, design: .rounded))
          .foregroundStyle(sky.ink).frame(width: height * 0.56, height: height * 0.56)
          .background(Circle().fill(sky.ink.opacity(0.12))).frame(height: height, alignment: .bottom)
      }
    }
  }
}

/// 아무도 일하지 않을 때 — 비는 그치고 쌍둥이가 우산 하나를 같이 쓰고 서 있다.
struct Resting: View {
  let height: CGFloat

  var body: some View {
    Image("Twins").resizable().interpolation(.high).fullColour().scaledToFit().frame(height: height)
  }
}

struct SmallView: View {
  let feed: WidgetFeed?
  let now: Date
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    let sky = Sky.of(scheme)
    GeometryReader { box in
      let lead = feed?.waiting.first ?? feed?.working.first
      ZStack(alignment: .topLeading) {
        if let feed, feed.idle {
          Resting(height: box.size.height * 0.58)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
            .padding(.trailing, 14).padding(.bottom, box.size.height * 0.07)
        } else if let feed {
          let line = Array((feed.waiting + feed.working).prefix(2))
          HStack(alignment: .bottom, spacing: -box.size.width * 0.02) {
            ForEach(line) { Walker(pane: $0, height: box.size.height * 0.60, sky: sky) }
          }
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
          .padding(.trailing, 10).padding(.bottom, box.size.height * 0.085)
        }
        Headline(feed: feed, lead: lead, now: now, sky: sky, compact: true).padding(14)
      }
    }
  }
}

struct Headline: View {
  let feed: WidgetFeed?
  let lead: WidgetFeed.Pane?
  let now: Date
  let sky: Sky
  let compact: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 1) {
      if let feed {
        if let ask = feed.waiting.first {
          Text(feed.waiting.count > 1 ? "\(feed.waiting.count)명이 기다려요" : "\(ask.name) · \(ask.ask ?? "답")")
            .font(.system(size: compact ? 15 : 17, weight: .bold, design: .rounded)).foregroundStyle(sky.amber)
          Text(ask.title).font(.system(size: 11, weight: .medium)).foregroundStyle(sky.dim)
        } else if !feed.working.isEmpty {
          Text("\(feed.working.count)명이 일하는 중")
            .font(.system(size: compact ? 15 : 17, weight: .bold, design: .rounded)).foregroundStyle(sky.ink)
          Text(lead?.title ?? "").font(.system(size: 11, weight: .medium)).foregroundStyle(sky.dim)
        } else {
          Text("비가 그쳤어요").font(.system(size: compact ? 15 : 17, weight: .bold, design: .rounded)).foregroundStyle(sky.ink)
          Text("일하는 캐릭터가 없어요").font(.system(size: 11, weight: .medium)).foregroundStyle(sky.dim)
        }
        if now.timeIntervalSince(feed.at) > WidgetFeed.staleAfter {
          Text(feed.at, format: .dateTime.hour().minute()).font(.system(size: 10, weight: .medium)).foregroundStyle(sky.dim)
        }
      } else {
        Text("카사텀").font(.system(size: 15, weight: .bold, design: .rounded)).foregroundStyle(sky.ink)
        Text("앱을 한 번 열면 보여요").font(.system(size: 11, weight: .medium)).foregroundStyle(sky.dim)
      }
    }
    .lineLimit(1)
  }
}

struct MediumView: View {
  let feed: WidgetFeed?
  let now: Date
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    let sky = Sky.of(scheme)
    GeometryReader { box in
      ZStack(alignment: .topLeading) {
        if let feed, feed.idle {
          Resting(height: box.size.height * 0.80)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
            .padding(.trailing, 24).padding(.bottom, box.size.height * 0.07)
        } else if let feed {
          let line = Array((feed.waiting + feed.working).prefix(5))
          HStack(alignment: .bottom, spacing: 0) {
            ForEach(line) { pane in
              Link(destination: pane.link) {
                VStack(spacing: 3) {
                  Walker(pane: pane, height: box.size.height * 0.56, sky: sky)
                  Text(pane.name).font(.system(size: 10.5, weight: .semibold, design: .rounded)).lineLimit(1)
                    .foregroundStyle(pane.ask == nil ? sky.dim : sky.amber)
                }
                .frame(maxWidth: .infinity)
              }
            }
          }
          .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
          .padding(.horizontal, 8).padding(.bottom, 7)
        }
        HStack(alignment: .top) {
          Headline(feed: feed, lead: feed?.waiting.first ?? feed?.working.first, now: now, sky: sky, compact: false)
          Spacer(minLength: 8)
          if let feed, !feed.waiting.isEmpty, !feed.working.isEmpty {
            Text("일하는 중 \(feed.working.count)").font(.system(size: 11, weight: .semibold, design: .rounded))
              .foregroundStyle(sky.dim).padding(.top, 3)
          }
        }
        .padding(.horizontal, 16).padding(.top, 13)
      }
    }
  }
}

/// 잠금 화면 한 칸 — 시스템이 한 색으로 그리므로 그림 없이 말로만.
struct LockView: View {
  let feed: WidgetFeed?

  var body: some View {
    VStack(alignment: .leading, spacing: 1) {
      Label(headline, systemImage: feed?.waiting.isEmpty == false ? "exclamationmark.bubble.fill" : "umbrella.fill")
        .font(.system(size: 14, weight: .semibold, design: .rounded))
      Text(detail).font(.system(size: 12)).opacity(0.75)
    }
    .lineLimit(1).frame(maxWidth: .infinity, alignment: .leading)
  }

  private var headline: String {
    guard let feed else { return "카사텀" }
    if let ask = feed.waiting.first {
      return feed.waiting.count > 1 ? "\(feed.waiting.count)명이 기다려요" : "\(ask.name) · \(ask.ask ?? "답")"
    }
    return feed.working.isEmpty ? "비가 그쳤어요" : "\(feed.working.count)명이 일하는 중"
  }

  private var detail: String {
    guard let feed else { return "앱을 한 번 열면 보여요" }
    return (feed.waiting.first ?? feed.working.first)?.title ?? "일하는 캐릭터가 없어요"
  }
}
