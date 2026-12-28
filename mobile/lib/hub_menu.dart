import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import 'glyphs.dart';

/// 방 화면 이름 줄의 메뉴. 앞의 넷이 데스크톱 사이드바와 같은 기본이고, 목록과 배치도를 바꾸는 것까지 다섯이 처음부터 서며, 나머지는 설정 「방 화면」에서 꺼내 쓴다.
enum HubMenuItem {
  find('찾기'),
  bell('알림'),
  settings('설정'),
  newRoom('새 방'),
  shape('목록·배치도'),
  docs('문서'),
  tools('PC 기능'),
  order('목록 순서');

  const HubMenuItem(this.label);

  final String label;

  IconData get icon => switch (this) {
    find => Glyphs.search,
    bell => Glyphs.notifications_outlined,
    settings => Glyphs.tab_settings,
    newRoom => Glyphs.add,
    shape => Glyphs.view_list_outlined,
    docs => Glyphs.tab_docs,
    tools => Glyphs.computer_outlined,
    order => Glyphs.swap_vert,
  };
}

/// 메뉴의 차례와 그중 세우는 것(데스크톱 `sidebar_menu.rs` 와 같은 규칙). 안 세우는 것도 차례를 지녀 다시 켜면 그 자리로 돌아온다.
@immutable
class HubMenu {
  const HubMenu({this.order = HubMenuItem.values, this.hidden = _spare});

  static const _spare = {HubMenuItem.docs, HubMenuItem.tools, HubMenuItem.order};

  final List<HubMenuItem> order;
  final Set<HubMenuItem> hidden;

  /// 저장한 차례. 저장 뒤에 생긴 메뉴는 기본 보이기로 끝에 붙는다.
  factory HubMenu.fromJson(Object? json) {
    if (json is! Map) return const HubMenu();
    List<HubMenuItem> read(Object? ids) => [
      if (ids is List)
        for (final id in ids.toSet())
          for (final item in HubMenuItem.values)
            if (item.name == id) item,
    ];
    final known = read(json['order']);
    if (known.isEmpty) return const HubMenu();
    final late = HubMenuItem.values.where((item) => !known.contains(item));
    return HubMenu(order: [...known, ...late], hidden: {...read(json['hidden']), ...late.where(_spare.contains)});
  }

  Map<String, Object?> toJson() => {
    'order': [for (final item in order) item.name],
    'hidden': [for (final item in hidden) item.name],
  };

  List<HubMenuItem> get shown => [for (final item in order) if (!hidden.contains(item)) item];

  HubMenu show(HubMenuItem item, bool on) => HubMenu(order: order, hidden: on ? ({...hidden}..remove(item)) : {...hidden, item});

  /// [from] 째를 [to] 째 틈에 놓는다(`ReorderableListView` 의 셈).
  HubMenu move(int from, int to) {
    final next = [...order];
    next.insert(to > from ? to - 1 : to, next.removeAt(from));
    return HubMenu(order: next, hidden: hidden);
  }

  @override
  bool operator ==(Object other) => other is HubMenu && listEquals(other.order, order) && setEquals(other.hidden, hidden);

  @override
  int get hashCode => Object.hash(Object.hashAll(order), Object.hashAllUnordered(hidden));
}
