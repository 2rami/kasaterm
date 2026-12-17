import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../look.dart';
import '../server.dart';
import '../status_style.dart';
import '../student_art.dart';
import 'controls.dart';
import '../glyphs.dart';

/// 찾기 판의 묶음 — 빈 검색일 때 이 차례로 머리를 달고 선다.
enum PaletteGroup {
  pane('이 칸'),
  action('동작'),
  session('세션'),
  room('방');

  const PaletteGroup(this.label);
  final String label;
}

/// 찾기 판 한 줄. 동작은 이미 허브·칸 메뉴에 있는 함수를 부를 뿐이다 — 여기서 새 동작을 짓지 않는다.
class PaletteItem {
  const PaletteItem({
    required this.group,
    required this.title,
    required this.run,
    this.subtitle,
    this.icon,
    this.pane,
    this.server,
    this.keywords = '',
    this.checked = false,
    this.attention = false,
  });

  final PaletteGroup group;
  final String title;
  final String? subtitle;

  /// 화면에 안 보이지만 찾기에 걸리는 말 — 캐릭터 이름·경로·같은 뜻의 다른 낱말.
  final String keywords;
  final IconData? icon;

  /// 세션 줄이면 그 칸 — 아이콘 자리에 얼굴을 그린다.
  final Pane? pane;
  final Server? server;

  /// 지금 고른 보기(모양·기기)다.
  final bool checked;

  /// 사람 손을 기다리는 칸이다 — 줄 오른쪽에 그 상태 낱말을 주의색으로.
  final bool attention;

  /// 판을 닫은 뒤에 부른다.
  final FutureOr<void> Function() run;
}

/// 허브가 서 있는 동안 찾기 판에 낼 줄을 짓는 곳. 칸 화면은 허브 위에 쌓인 다른 길이라 위젯 나무로는 허브에
/// 닿지 않는다 — 그래서 허브가 스스로 여기 올라선다.
abstract class PaletteHost {
  static PaletteHost? current;

  /// [paneKey] 가 있으면 그 칸 묶음을 맨 앞에. 칸 화면이 [offerPaneCommands] 로 내놓은 동작은 판이 붙인다.
  List<PaletteItem> paletteItems({String? paneKey});
}

final Map<String, List<PaletteItem> Function()> _screenCommands = {};

/// 칸 화면이 열려 있는 동안 그 칸만의 동작(터미널·대화 전환 등)을 찾기 판에 내놓는다. [paneKey] 는
/// [showPalette] 에 주는 것과 같은 값(`Pane.viewKey`)이고, 돌려준 함수로 거둔다.
VoidCallback offerPaneCommands(String paneKey, List<PaletteItem> Function() commands) {
  _screenCommands[paneKey] = commands;
  return () {
    if (identical(_screenCommands[paneKey], commands)) _screenCommands.remove(paneKey);
  };
}

/// 찾기 판 — 검색창 하나로 세션·방·경로를 찾아 가고 허브·칸 메뉴의 동작을 부른다(design.md 「찾기」).
/// [paneId] 는 칸 화면에서 열 때 그 칸의 `Pane.viewKey`(기기가 여럿이면 `%N` 이 겹친다) — 옛 `Pane.id` 도
/// 하나뿐이면 받는다.
Future<void> showPalette(BuildContext context, {String? paneId}) async {
  final host = PaletteHost.current;
  final items = [
    if (paneId != null) ...?_screenCommands[paneId]?.call(),
    ...?host?.paletteItems(paneKey: paneId),
  ];
  final chosen = await showGeneralDialog<PaletteItem>(
    context: context,
    barrierDismissible: true,
    barrierLabel: '찾기 닫기',
    barrierColor: Colors.black.withValues(alpha: 0.32),
    transitionDuration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 180),
    pageBuilder: (context, _, _) => _PaletteSheet(items: items),
    transitionBuilder: (context, anim, _, child) {
      final curved = CurvedAnimation(parent: anim, curve: Curves.easeOutCubic);
      return FadeTransition(
        opacity: curved,
        child: SlideTransition(
          position: Tween(begin: const Offset(0, -0.04), end: Offset.zero).animate(curved),
          child: child,
        ),
      );
    },
  );
  if (chosen != null) await chosen.run();
}

const _choseong = 'ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ';

/// 한글 음절을 첫소리로 — 「ㅋㅅㅌ」로 「카사텀」을 찾는다. 음절이 아닌 글자는 그대로 둔다.
String initials(String text) => String.fromCharCodes([
  for (final c in text.runes)
    if (c >= 0xAC00 && c <= 0xD7A3) _choseong.codeUnitAt((c - 0xAC00) ~/ 588) else c,
]);

/// 검색어에 맞는 줄을 맞은 정도 차례로 — 제목이 검색어로 시작 → 제목에 든다 → 다른 말에 든다. 같은 정도면 원래
/// 차례를 지킨다. 검색어는 빈칸으로 나눠 낱말마다 어딘가에 들어야 하고, 첫소리만 친 낱말은 첫소리끼리 견준다.
List<PaletteItem> paletteFilter(List<PaletteItem> items, String query) {
  final words = query.toLowerCase().split(RegExp(r'\s+')).where((w) => w.isNotEmpty).toList();
  if (words.isEmpty) return items;
  final whole = words.join(' ');
  final scored = <(int, int, PaletteItem)>[];
  for (final (i, item) in items.indexed) {
    final title = item.title.toLowerCase();
    final hay = '$title ${item.subtitle ?? ''} ${item.keywords}'.toLowerCase();
    final hayInitials = initials(hay);
    bool has(String w) => hay.contains(w) || (_onlyInitials(w) && hayInitials.contains(w));
    if (!words.every(has)) continue;
    final score = title.startsWith(whole) || initials(title).startsWith(whole)
        ? 0
        : title.contains(whole) || initials(title).contains(whole)
        ? 1
        : 2;
    scored.add((score, i, item));
  }
  scored.sort((a, b) => a.$1 != b.$1 ? a.$1.compareTo(b.$1) : a.$2.compareTo(b.$2));
  return [for (final s in scored) s.$3];
}

bool _onlyInitials(String w) => w.runes.every((c) => _choseong.runes.contains(c));

class _PaletteSheet extends StatefulWidget {
  const _PaletteSheet({required this.items});

  final List<PaletteItem> items;

  @override
  State<_PaletteSheet> createState() => _PaletteSheetState();
}

class _PaletteSheetState extends State<_PaletteSheet> {
  final _query = TextEditingController();
  final _scroll = ScrollController();
  late List<PaletteItem> _shown = widget.items;

  /// 칠한 줄 — Enter·하드웨어 키보드 ↑↓ 가 고르는 줄. 검색어가 있을 때만 첫 줄에서 시작한다.
  int? _lit;

  @override
  void dispose() {
    _query.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _search(String text) => setState(() {
    _shown = paletteFilter(widget.items, text);
    _lit = text.trim().isEmpty || _shown.isEmpty ? null : 0;
  });

  void _pick(PaletteItem item) => Navigator.of(context).pop(item);

  KeyEventResult _key(FocusNode _, KeyEvent e) {
    if (e is! KeyDownEvent && e is! KeyRepeatEvent) return KeyEventResult.ignored;
    final n = _shown.length;
    if (n == 0) return KeyEventResult.ignored;
    final step = switch (e.logicalKey) {
      LogicalKeyboardKey.arrowDown => 1,
      LogicalKeyboardKey.arrowUp => -1,
      _ => 0,
    };
    if (step == 0) return KeyEventResult.ignored;
    setState(() => _lit = ((_lit ?? (step > 0 ? -1 : 0)) + step) % n);
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final media = MediaQuery.of(context);
    final searching = _query.text.trim().isNotEmpty;
    final rows = <Widget>[];
    PaletteGroup? group;
    for (final (i, item) in _shown.indexed) {
      if (!searching && item.group != group) {
        group = item.group;
        rows.add(Padding(
          padding: const EdgeInsets.fromLTRB(Look.cardPad + 4, 12, Look.cardPad, 4),
          child: Text(
            item.group.label,
            style: theme.textTheme.bodySmall?.copyWith(
              fontWeight: FontWeight.w600,
              color: scheme.onSurfaceVariant,
            ),
          ),
        ));
      }
      rows.add(_PaletteRow(key: ValueKey('palette-$i-${item.title}'), item: item, lit: i == _lit, onTap: () => _pick(item)));
    }
    if (_shown.isEmpty) {
      rows.add(Padding(
        padding: const EdgeInsets.all(Look.groupGap),
        child: Column(
          children: [
            Text(
              '「${_query.text.trim()}」에 맞는 것이 없어요',
              textAlign: TextAlign.center,
              style: theme.textTheme.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
            ),
            const SizedBox(height: Look.fieldGap),
            FilledButton.tonal(
              onPressed: () {
                _query.clear();
                _search('');
              },
              child: const Text('검색어 지우기'),
            ),
          ],
        ),
      ));
    }
    return SafeArea(
      child: Padding(
        padding: EdgeInsets.fromLTRB(Look.cardGap, Look.cardGap, Look.cardGap, media.viewInsets.bottom + Look.cardGap),
        child: Align(
          alignment: Alignment.topCenter,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: Look.paletteMaxW),
            child: ModalLook(
              child: Material(
                key: const Key('palette'),
                color: theme.dialogTheme.backgroundColor ?? scheme.surfaceContainerHigh,
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(Look.dialogRadius)),
                clipBehavior: Clip.antiAlias,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Padding(
                      padding: const EdgeInsets.fromLTRB(Look.cardGap, Look.cardGap, 4, 4),
                      child: Row(
                        children: [
                          Expanded(
                            child: Focus(
                              onKeyEvent: _key,
                              child: TextField(
                                key: const Key('palette-query'),
                                controller: _query,
                                autofocus: true,
                                textInputAction: TextInputAction.go,
                                onChanged: _search,
                                onSubmitted: (_) {
                                  final lit = _lit ?? (_shown.length == 1 ? 0 : null);
                                  if (lit != null && lit < _shown.length) _pick(_shown[lit]);
                                },
                                decoration: InputDecoration(
                                  hintText: '세션 · 방 · 경로 · 동작 찾기',
                                  prefixIcon: Icon(Glyphs.search, size: Look.iconSize),
                                ),
                              ),
                            ),
                          ),
                          IconButton(
                            tooltip: '닫기',
                            onPressed: () => Navigator.of(context).pop(),
                            icon: Icon(Glyphs.close, size: Look.iconSize),
                          ),
                        ],
                      ),
                    ),
                    Flexible(
                      child: ListView(
                        controller: _scroll,
                        shrinkWrap: true,
                        keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.manual,
                        padding: const EdgeInsets.only(bottom: Look.cardGap),
                        children: rows,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _PaletteRow extends StatelessWidget {
  const _PaletteRow({super.key, required this.item, required this.lit, required this.onTap});

  final PaletteItem item;
  final bool lit;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final pane = item.pane;
    final face = pane == null
        ? null
        : StudentFace(
            server: item.server,
            slug: pane.slug,
            url: pane.slug == null || item.server == null ? null : item.server!.avatar(pane.slug!, machine: pane.machine),
            shell: pane.isShell,
            size: Look.tile,
          );
    final trailing = item.checked
        ? Icon(Glyphs.check, size: Look.iconSize, color: theme.colorScheme.primary)
        : item.attention && pane != null
        ? Text(
            pane.statusWord,
            style: theme.textTheme.bodySmall?.copyWith(color: StatusStyle.attention, fontWeight: FontWeight.w600),
          )
        : null;
    return SettingsRow(
      icon: item.icon ?? Glyphs.chevron_right,
      logo: face == null ? null : ClipOval(child: face),
      title: item.title,
      subtitle: item.subtitle,
      trailing: trailing,
      selected: lit,
      tone: item.group.index,
      onTap: onTap,
    );
  }
}
