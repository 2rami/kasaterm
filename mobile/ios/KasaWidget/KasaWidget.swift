import SwiftUI
import WidgetKit

struct WorkEntry: TimelineEntry {
  let date: Date
  let feed: WidgetFeed?
}

/// 새 상태는 앱이 적고 `reloadTimelines` 로 부른다(앞에 있을 때, 그리고 캐릭터 알림이 앱을 깨울 때). 여기서는 상태가
/// 낡는 순간에만 한 번 더 그려 시각을 붙인다.
struct WorkProvider: TimelineProvider {
  func placeholder(in context: Context) -> WorkEntry { WorkEntry(date: .now, feed: .sample) }

  func getSnapshot(in context: Context, completion: @escaping (WorkEntry) -> Void) {
    completion(WorkEntry(date: .now, feed: WidgetFeed.read() ?? (context.isPreview ? .sample : nil)))
  }

  func getTimeline(in context: Context, completion: @escaping (Timeline<WorkEntry>) -> Void) {
    let feed = WidgetFeed.read()
    var entries = [WorkEntry(date: .now, feed: feed)]
    if let stale = feed?.at.addingTimeInterval(WidgetFeed.staleAfter + 1), stale > .now {
      entries.append(WorkEntry(date: stale, feed: feed))
    }
    completion(Timeline(entries: entries, policy: .never))
  }
}

struct WorkWidgetView: View {
  let entry: WorkEntry
  @Environment(\.widgetFamily) private var family
  @Environment(\.colorScheme) private var scheme

  var body: some View {
    let lead = entry.feed?.waiting.first ?? entry.feed?.working.first
    Group {
      switch family {
      case .accessoryRectangular: LockView(feed: entry.feed)
      case .systemSmall: SmallView(feed: entry.feed, now: entry.date)
      default: MediumView(feed: entry.feed, now: entry.date)
      }
    }
    .widgetURL(lead?.link ?? URL(string: "kasaterm://open"))
    .containerBackground(for: .widget) {
      if family != .accessoryRectangular { RainScene(sky: .of(scheme), wet: entry.feed?.idle == false) }
    }
  }
}

@main
struct KasaWidget: Widget {
  var body: some WidgetConfiguration {
    StaticConfiguration(kind: "work", provider: WorkProvider()) { WorkWidgetView(entry: $0) }
      .configurationDisplayName("일하는 캐릭터")
      .description("누가 일하고 있고 누가 답을 기다리는지 보여요. 누르면 그 대화가 열려요.")
      .supportedFamilies([.systemSmall, .systemMedium, .accessoryRectangular])
      .contentMarginsDisabled()
  }
}

extension WidgetFeed {
  /// 위젯 고르는 화면에 서는 본보기.
  static var sample: WidgetFeed {
    let pane = { (name: String, slug: String, title: String) in
      Pane(id: slug, name: name, title: title, slug: slug, machine: nil, pane: "", ask: nil)
    }
    return WidgetFeed(at: .now, waiting: [], working: [
      pane("츠유", "kasa_tsuyu", "화면 다듬기"), pane("아메", "kasa_ame", "디스크 정리"), pane("키리", "kasa_kiri", "위젯 만들기"),
    ])
  }
}
