import 'dart:async';

import 'package:flutter/material.dart';

import '../key_bar_prefs.dart';
import '../look.dart';
import '../twins_loading.dart';
import 'controls.dart';

/// 터미널 화면 밖에서(찾기 판 「키 줄 바꾸기」) 이 페이지를 연다 — 설정 안에서 열 때와 같은 단추 결로.
Future<void> openTerminalSettings(BuildContext context) => Navigator.of(context).push(
  MaterialPageRoute<void>(
    builder: (context) => Theme(
      data: settingsControlsTheme(Theme.of(context)),
      child: const TerminalSettingsScreen(),
    ),
  ),
);

/// 설정 「화면 → 터미널」 — 데스크톱 「터미널」 쪽의 폰 짝. 지금은 키 줄 하나다: 키마다 보이기·숨기기, 손잡이로
/// 차례 바꾸기, 기본값으로 되돌리기. 값은 이 폰에만 둔다(`keyBarLayout`).
class TerminalSettingsScreen extends StatefulWidget {
  const TerminalSettingsScreen({super.key});

  @override
  State<TerminalSettingsScreen> createState() => _TerminalSettingsScreenState();
}

class _TerminalSettingsScreenState extends State<TerminalSettingsScreen> {
  @override
  void initState() {
    super.initState();
    unawaited(keyBarLayout.ensureLoaded());
  }

  @override
  Widget build(BuildContext context) => TwinBackdrop(
    child: Scaffold(
      backgroundColor: Colors.transparent,
      appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('터미널')),
      body: ValueListenableBuilder<KeyBarLayout>(
        valueListenable: keyBarLayout,
        builder: (context, layout, _) => _page(context, layout),
      ),
    ),
  );

  Widget _page(BuildContext context, KeyBarLayout layout) {
    final theme = Theme.of(context);
    final tone = TwinTone.of(context);
    const side = EdgeInsets.symmetric(horizontal: Look.pagePad);
    // 줄을 끌어 화면 끝에 닿으면 페이지가 따라 굴러야 해서 목록을 페이지 스크롤의 한 조각으로 둔다.
    return CustomScrollView(
      slivers: [
        SliverPadding(
          padding: side,
          sliver: SliverList.list(
            children: [
              SettingsGroup(
                title: '미리보기',
                children: [
                  ExcludeSemantics(
                    child: KeyRow(
                      keys: [
                        for (final key in layout.shown)
                          KeyChip(label: key.label, icon: key.icon, onTap: () {}),
                      ],
                    ),
                  ),
                ],
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(4, Look.groupGap, 4, Look.groupTitleGap),
                child: Text(
                  '키 줄',
                  style: theme.textTheme.labelMedium?.copyWith(color: theme.colorScheme.onSurfaceVariant),
                ),
              ),
            ],
          ),
        ),
        SliverPadding(
          padding: side,
          sliver: DecoratedSliver(
            decoration: tone.cardBox(),
            sliver: SliverReorderableList(
              itemCount: layout.order.length,
              onReorder: (from, to) => keyBarLayout.set(layout.moved(from, to)),
              proxyDecorator: (child, _, _) => Material(
                color: tone.card,
                elevation: 6,
                borderRadius: Look.corners,
                child: child,
              ),
              itemBuilder: (context, i) => _KeyLine(
                key: ValueKey(layout.order[i].id),
                termKey: layout.order[i],
                index: i,
                shown: !layout.hidden.contains(layout.order[i]),
                onToggle: () => keyBarLayout.set(keyBarLayout.value.toggled(layout.order[i])),
              ),
            ),
          ),
        ),
        SliverPadding(
          padding: const EdgeInsets.fromLTRB(Look.pagePad, Look.groupGap, Look.pagePad, Look.groupGap * 2),
          sliver: SliverToBoxAdapter(
            child: Align(
              alignment: Alignment.centerLeft,
              child: OutlinedButton.icon(
                key: const Key('key-bar-reset'),
                onPressed: layout.isStandard ? null : () => keyBarLayout.set(KeyBarLayout.standard),
                icon: const Icon(Icons.restart_alt_rounded),
                label: const Text('기본값으로 되돌리기'),
              ),
            ),
          ),
        ),
      ],
    );
  }
}

/// 키 하나의 줄 — 키 모양 · 이름 · 보이기 스위치 · 옮기기 손잡이. 숨긴 키는 모양을 흐리게.
class _KeyLine extends StatelessWidget {
  const _KeyLine({
    super.key,
    required this.termKey,
    required this.index,
    required this.shown,
    required this.onToggle,
  });

  final TermKey termKey;
  final int index;
  final bool shown;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (index > 0) const Divider(height: 1, indent: Look.cardPad + Look.keyPreviewW + 12),
        ConstrainedBox(
          constraints: const BoxConstraints(minHeight: Look.settingRow),
          child: Padding(
            padding: const EdgeInsets.only(left: Look.cardPad, right: 4),
            child: Row(
              children: [
                SizedBox(
                  width: Look.keyPreviewW,
                  child: Center(
                    child: IgnorePointer(
                      child: ExcludeSemantics(
                        child: Opacity(
                          opacity: shown ? 1 : 0.45,
                          child: KeyChip(label: termKey.label, icon: termKey.icon, onTap: () {}),
                        ),
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 12),
                // 이름과 스위치를 한 마디로 — 읽어 주기가 「Esc, 켬」처럼 무엇을 켜는지 말한다.
                Expanded(
                  child: MergeSemantics(
                    child: Row(
                      children: [
                        Expanded(
                          child: Text(
                            termKey.title,
                            style: theme.textTheme.titleSmall?.copyWith(
                              color: shown ? null : theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ),
                        Switch(value: shown, onChanged: (_) => onToggle()),
                      ],
                    ),
                  ),
                ),
                ReorderableDragStartListener(
                  index: index,
                  child: Tooltip(
                    message: '${termKey.title} 옮기기',
                    child: const SizedBox.square(
                      dimension: Look.tap,
                      child: Icon(Icons.drag_handle_rounded),
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}
