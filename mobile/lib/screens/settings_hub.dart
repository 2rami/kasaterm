import 'dart:async';

import 'package:flutter/material.dart';

import '../apple_look.dart';
import '../glyphs.dart';
import '../hub_menu.dart';
import '../hub_model.dart';
import '../hub_prefs.dart';
import '../look.dart';
import 'controls.dart';

/// 설정 「방 화면」 — 기기를 고르는 방법, 방을 접고 펼지, 이름 옆에 세울 메뉴와 그 차례. 데스크톱 「창과 칸 · 사이드바」의 짝이다.
class HubSettingsScreen extends StatelessWidget {
  const HubSettingsScreen({super.key, required this.model});

  final HubModel model;

  @override
  Widget build(BuildContext context) => SettingsBackdrop(
    child: Scaffold(
      backgroundColor: Colors.transparent,
      appBar: AppBar(title: const Text('방 화면')),
      body: ListenableBuilder(
        listenable: model,
        builder: (context, _) {
          final view = model.view;
          final menu = view.menu;
          void set(HubView next) => unawaited(model.setView(next));
          return ListView(
            padding: EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.groupGap + MediaQuery.paddingOf(context).bottom),
            children: [
              SettingsGroup(
                footer: '한 줄로 두면 맨 위에 기기가 다 보여요. 이름으로 두면 이름을 눌러 바꿔요.',
                children: [
                  SettingsRow(
                    icon: Glyphs.devices_outlined,
                    title: '기기 고르기',
                    trailing: ChoiceSegments<bool>(
                      key: const Key('hub-device-row'),
                      segments: const [
                        ButtonSegment(value: true, label: Text('한 줄로')),
                        ButtonSegment(value: false, label: Text('이름')),
                      ],
                      showSelectedIcon: false,
                      selected: view.deviceRow,
                      onChanged: (on) => set(view.copyWith(deviceRow: on)),
                    ),
                  ),
                  SettingsRow(
                    tone: 2,
                    icon: Glyphs.grid_view_outlined,
                    title: '칸 보기',
                    trailing: ChoiceSegments<bool>(
                      key: const Key('hub-shape'),
                      segments: const [
                        ButtonSegment(value: false, label: Text('배치도')),
                        ButtonSegment(value: true, label: Text('목록')),
                      ],
                      showSelectedIcon: false,
                      selected: view.list,
                      onChanged: (on) => set(view.copyWith(list: on)),
                    ),
                  ),
                  SettingsRow(
                    tone: 1,
                    icon: Glyphs.meeting_room_outlined,
                    title: '방의 칸',
                    trailing: ChoiceSegments<bool>(
                      key: const Key('hub-fold'),
                      segments: const [
                        ButtonSegment(value: false, label: Text('펼치기')),
                        ButtonSegment(value: true, label: Text('접기')),
                      ],
                      showSelectedIcon: false,
                      selected: view.fold,
                      onChanged: (on) => set(view.copyWith(fold: on)),
                    ),
                  ),
                ],
              ),
              SettingsGroup(
                title: '메뉴',
                footer: '기기 이름 옆에 이 차례로 서요. 자리가 모자라면 아래 것부터 숨어요.',
                children: [
                  ReorderableListView(
                    shrinkWrap: true,
                    physics: const NeverScrollableScrollPhysics(),
                    buildDefaultDragHandles: false,
                    onReorder: (from, to) => set(view.copyWith(menu: menu.move(from, to))),
                    children: [
                      for (final (i, item) in menu.order.indexed)
                        SettingsRow(
                          key: ValueKey('hub-menu-row-${item.name}'),
                          tone: i,
                          icon: item.icon,
                          title: item.label,
                          trailing: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Switch.adaptive(
                                value: !menu.hidden.contains(item),
                                onChanged: (on) => set(view.copyWith(menu: menu.show(item, on))),
                              ),
                              ReorderableDragStartListener(
                                index: i,
                                child: Padding(
                                  padding: const EdgeInsets.only(left: 10, top: 10, bottom: 10),
                                  child: Icon(Glyphs.drag_handle, size: 18, color: Theme.of(context).colorScheme.onSurfaceVariant, semanticLabel: '${item.label} 옮기기'),
                                ),
                              ),
                            ],
                          ),
                        ),
                    ],
                  ),
                ],
              ),
              if (menu != const HubMenu())
                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton(
                    key: const Key('hub-menu-reset'),
                    onPressed: () => set(view.copyWith(menu: const HubMenu())),
                    child: const Text('기본값으로'),
                  ),
                ),
            ],
          );
        },
      ),
    ),
  );
}
