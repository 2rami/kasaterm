import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/semantics.dart';

import '../grid_canvas.dart';
import '../key_bar_prefs.dart';
import '../look.dart';
import '../term_type_prefs.dart';
import '../twins_loading.dart';
import 'controls.dart';
import '../glyphs.dart';

/// 터미널 화면 밖에서(찾기 판 「키 줄 바꾸기」) 이 페이지를 연다 — 설정 안에서 열 때와 같은 단추 결로.
Future<void> openTerminalSettings(BuildContext context) => Navigator.of(context).push(
  MaterialPageRoute<void>(
    builder: (context) => Theme(data: settingsControlsTheme(Theme.of(context)), child: const TerminalSettingsScreen()),
  ),
);

/// 설정 「화면 → 터미널」 — 데스크톱 「터미널」 쪽의 폰 짝. 글자(크기·줄 간격)와 키 줄이다. 키 줄은 칩만으로 고친다: 위 키 줄은
/// 실제 키 줄과 같은 칩이라 그 자체가 미리보기고, 꾹 눌러 끌면 차례가, 누르면 아래로 빠진다. 아래 칩을 누르면
/// 키 줄 끝에 붙는다. 키마다 줄을 깔고 스위치를 달았더니 스위치 열여덟 개가 늘어서 보기 싫었다.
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
    unawaited(termType.ensureLoaded());
  }

  @override
  Widget build(BuildContext context) => TwinBackdrop(
    child: Scaffold(
      backgroundColor: Colors.transparent,
      appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('터미널')),
      body: ListenableBuilder(
        listenable: Listenable.merge([keyBarLayout, termType]),
        builder: (context, _) => _page(context, keyBarLayout.value, termType.value),
      ),
    ),
  );

  Widget _page(BuildContext context, KeyBarLayout layout, TermType type) {
    final theme = Theme.of(context);
    final dim = theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant);
    const inCard = EdgeInsets.all(Look.cardPad);
    return SafeArea(
      top: false,
      child: ListView(
        padding: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.groupGap * 2),
        children: [
          _TypeGroup(type: type),
          SettingsGroup(
            title: '키 줄',
            children: [
              Padding(
                padding: inCard,
                child: _ShownKeys(layout: layout),
              ),
            ],
          ),
          Padding(
            padding: const EdgeInsets.fromLTRB(4, Look.groupTitleGap, 4, 0),
            child: Text('꾹 눌러 끌면 차례가 바뀌고, 누르면 아래로 빠져요', style: dim),
          ),
          SettingsGroup(
            title: '더 넣을 키',
            children: [
              Padding(
                padding: inCard,
                child: layout.hidden.isEmpty
                    ? Text('모든 키가 키 줄에 있어요', style: dim)
                    : Wrap(
                        spacing: Look.keyWrapGap,
                        runSpacing: Look.keyWrapGap,
                        children: [
                          for (final key in layout.hidden)
                            Semantics(
                              key: ValueKey('add-${key.id}'),
                              container: true,
                              excludeSemantics: true,
                              button: true,
                              label: key.title,
                              hint: '키 줄 끝에 넣기',
                              onTap: () => _add(key),
                              child: Tooltip(
                                message: key.title,
                                child: _EditChip(termKey: key, adding: true, onTap: () => _add(key)),
                              ),
                            ),
                        ],
                      ),
              ),
            ],
          ),
          Padding(
            padding: const EdgeInsets.only(top: Look.groupTitleGap),
            child: Align(
              alignment: Alignment.centerLeft,
              child: TextButton(
                key: const Key('key-bar-reset'),
                onPressed: layout.isStandard ? null : () => keyBarLayout.set(KeyBarLayout.standard),
                child: const Text('기본값으로'),
              ),
            ),
          ),
        ],
      ),
    );
  }

  void _add(TermKey key) => keyBarLayout.set(keyBarLayout.value.added(key));
}

/// 글자 크기와 줄 간격. 맨 위 미리보기는 터미널과 같은 글꼴로 그려 고르는 대로 바뀐다.
class _TypeGroup extends StatelessWidget {
  const _TypeGroup({required this.type});

  final TermType type;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final size = type.size;
    final auto = autoTermFont(MediaQuery.sizeOf(context).width);
    final spacing = type.spacing;
    return SettingsGroup(
      title: '글자',
      inset: Look.cardPad,
      children: [
        Padding(
          padding: const EdgeInsets.all(Look.cardPad),
          // 글자만 둔다 — 한글은 격자가 두 칸에 맞춰 키워 그리는데 보통 글은 그 글꼴의 반 칸 폭으로 겹쳐 찍는다.
          child: Text(
            '~/work \$ git status\nOn branch main\nnothing to commit, working tree clean',
            key: const Key('term-type-preview'),
            softWrap: false,
            overflow: TextOverflow.clip,
            style: termTextStyle(size ?? auto, color: scheme.onSurface),
          ),
        ),
        _TypeRow(
          title: '화면 폭에 맞추기',
          subtitle: '데스크톱 칸 하나가 폭을 채우는 크기로 골라요',
          trailing: Switch.adaptive(
            key: const Key('term-font-auto'),
            value: size == null,
            onChanged: (on) => termType.set(type.withSize(on ? null : auto)),
          ),
        ),
        if (size != null)
          _TypeRow(
            title: '글자 크기',
            trailing: _Stepper(
              key: const Key('term-font-size'),
              name: '글자 크기',
              value: '${size.round()}pt',
              onLess: size > TermType.minSize ? () => termType.set(type.withSize(size - 1)) : null,
              onMore: size < TermType.maxSize ? () => termType.set(type.withSize(size + 1)) : null,
            ),
          ),
        _TypeRow(
          title: '줄 간격',
          subtitle: '줄 사이를 넓히거나 좁혀요',
          trailing: _Stepper(
            key: const Key('term-line-spacing'),
            name: '줄 간격',
            value: spacing == 0 ? '기본' : '${spacing > 0 ? '+' : ''}$spacing%',
            onLess: spacing > TermType.minSpacing
                ? () => termType.set(type.withSpacing(spacing - TermType.spacingStep))
                : null,
            onMore: spacing < TermType.maxSpacing
                ? () => termType.set(type.withSpacing(spacing + TermType.spacingStep))
                : null,
          ),
        ),
      ],
    );
  }
}

class _TypeRow extends StatelessWidget {
  const _TypeRow({required this.title, this.subtitle, required this.trailing});

  final String title;
  final String? subtitle;
  final Widget trailing;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Look.settingRow),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: Look.cardPad, vertical: 6),
        child: Row(
          children: [
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(title, style: theme.textTheme.titleSmall),
                  if (subtitle != null) ...[
                    const SizedBox(height: Look.rowGap),
                    Text(
                      subtitle!,
                      style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
                    ),
                  ],
                ],
              ),
            ),
            const SizedBox(width: 8),
            trailing,
          ],
        ),
      ),
    );
  }
}

/// `−` 값 `+` — 범위 끝에서는 더 갈 수 없는 쪽을 끈다.
class _Stepper extends StatelessWidget {
  const _Stepper({super.key, required this.name, required this.value, this.onLess, this.onMore});

  final String name;
  final String value;
  final VoidCallback? onLess;
  final VoidCallback? onMore;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return DecoratedBox(
      decoration: ShapeDecoration(
        color: theme.colorScheme.surfaceContainerHighest,
        shape: const StadiumBorder(),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          IconButton(
            tooltip: '$name 줄이기',
            visualDensity: VisualDensity.compact,
            onPressed: onLess,
            icon: Icon(Glyphs.remove, size: Look.iconSize),
          ),
          SizedBox(
            width: 52,
            child: Text(
              value,
              textAlign: TextAlign.center,
              style: theme.textTheme.titleSmall?.copyWith(fontFeatures: const [FontFeature.tabularFigures()]),
            ),
          ),
          IconButton(
            tooltip: '$name 늘리기',
            visualDensity: VisualDensity.compact,
            onPressed: onMore,
            icon: Icon(Glyphs.add, size: Look.iconSize),
          ),
        ],
      ),
    );
  }
}

/// 위 키 줄 — 칩을 꾹 눌러 끄는 동안 손가락이 칩의 앞·뒤 반쪽 어디에 있나로 자리를 미리 바꿔 보여 주고,
/// 놓는 곳과 상관없이 그 차례로 정한다.
class _ShownKeys extends StatefulWidget {
  const _ShownKeys({required this.layout});

  final KeyBarLayout layout;

  @override
  State<_ShownKeys> createState() => _ShownKeysState();
}

class _ShownKeysState extends State<_ShownKeys> {
  TermKey? _dragging;
  List<TermKey>? _preview;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final keys = _preview ?? widget.layout.shown;
    if (keys.isEmpty) {
      return Text(
        '아래에서 키를 골라 넣어요',
        style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
      );
    }
    return Wrap(
      spacing: Look.keyWrapGap,
      runSpacing: Look.keyWrapGap,
      children: [
        for (final (i, key) in keys.indexed)
          // 열쇠로 묶어야 차례가 바뀌어도 끌고 있는 칩의 상태가 그대로 따라간다. 뜻 묶음이 바뀌는 자리는 한 틈 더
          // 벌려 키 줄의 알약 판 나눔을 비춘다.
          KeyedSubtree(
            key: ValueKey(key.id),
            child: Padding(
              padding: EdgeInsets.only(
                right: i < keys.length - 1 && keys[i + 1].group != key.group ? Look.keyWrapGap : 0,
              ),
              child: Builder(builder: (slot) => _slot(slot, theme, key, i, keys.length)),
            ),
          ),
      ],
    );
  }

  Widget _slot(BuildContext slot, ThemeData theme, TermKey key, int index, int count) {
    void remove() => keyBarLayout.set(keyBarLayout.value.removed(key));
    void moveTo(int to) => keyBarLayout.set(keyBarLayout.value.moved(key, to));
    final chip = _EditChip(termKey: key, adding: false, onTap: remove);
    return DragTarget<TermKey>(
      onWillAcceptWithDetails: (_) => true,
      onMove: (details) => _hover(slot, key, details.offset),
      builder: (_, _, _) => LongPressDraggable<TermKey>(
        data: key,
        dragAnchorStrategy: pointerDragAnchorStrategy,
        feedback: Theme(
          data: theme,
          child: _Lifted(termKey: key),
        ),
        childWhenDragging: Opacity(opacity: 0.3, child: chip),
        onDragStarted: () => setState(() {
          _dragging = key;
          _preview = [...widget.layout.shown];
        }),
        onDragEnd: (_) => _drop(),
        child: Semantics(
          container: true,
          excludeSemantics: true,
          button: true,
          label: key.title,
          hint: '빼기',
          onTap: remove,
          customSemanticsActions: {
            if (index > 0) const CustomSemanticsAction(label: '앞으로 옮기기'): () => moveTo(index - 1),
            if (index < count - 1) const CustomSemanticsAction(label: '뒤로 옮기기'): () => moveTo(index + 1),
          },
          child: chip,
        ),
      ),
    );
  }

  void _hover(BuildContext slot, TermKey target, Offset pointer) {
    final dragging = _dragging;
    final keys = _preview;
    if (dragging == null || keys == null || target == dragging) return;
    final box = slot.findRenderObject();
    if (box is! RenderBox || !box.hasSize) return;
    final after = box.globalToLocal(pointer).dx > box.size.width / 2;
    final rest = [...keys]..remove(dragging);
    final next = rest..insert(rest.indexOf(target) + (after ? 1 : 0), dragging);
    if (listEquals(next, keys)) return;
    setState(() => _preview = next);
  }

  void _drop() {
    final dragging = _dragging;
    final keys = _preview;
    if (mounted) {
      setState(() {
        _dragging = null;
        _preview = null;
      });
    }
    if (dragging == null || keys == null) return;
    keyBarLayout.set(keyBarLayout.value.moved(dragging, keys.indexOf(dragging)));
  }
}

/// 키 하나 — 키 줄과 같은 그림 단추를 한 칸짜리 알약(원)에 담는다. 모서리의 − 는 누르면 빠진다는 표, + 는 누르면
/// 들어간다는 표. 누름은 원 전체다.
class _EditChip extends StatelessWidget {
  const _EditChip({required this.termKey, required this.adding, required this.onTap});

  final TermKey termKey;
  final bool adding;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    // 표의 가운데를 원 둘레의 오른쪽 위(45°)에 얹는다.
    final at = Look.tap / 2 * (1 - math.sqrt1_2) - Look.keyBadge / 2;
    return Stack(
      clipBehavior: Clip.none,
      children: [
        KeyPad(
          children: [KeyPadButton.term(termKey, onTap: onTap)],
        ),
        Positioned(
          top: at,
          right: at,
          child: IgnorePointer(
            child: Container(
              width: Look.keyBadge,
              height: Look.keyBadge,
              decoration: BoxDecoration(
                shape: BoxShape.circle,
                color: adding ? scheme.primary : scheme.onSurfaceVariant,
              ),
              child: Icon(
                adding ? Glyphs.add_rounded : Glyphs.remove_rounded,
                size: Look.keyBadgeIcon,
                color: adding ? scheme.onPrimary : scheme.surface,
              ),
            ),
          ),
        ),
      ],
    );
  }
}

/// 끌고 있는 칩 — 손가락 위로 띄우고 그 위 말풍선에 키 이름을 단다. 손가락이 칩을 가리지 않게.
class _Lifted extends StatelessWidget {
  const _Lifted({required this.termKey});

  final TermKey termKey;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    // 끄는 칩은 화면 위층에 따로 그려져 페이지의 글 바탕을 못 물려받는다.
    return Material(
      type: MaterialType.transparency,
      child: FractionalTranslation(
        translation: const Offset(-0.5, -1),
        child: Padding(
          padding: const EdgeInsets.only(bottom: Look.fieldGap),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              DecoratedBox(
                decoration: BoxDecoration(color: scheme.inverseSurface, borderRadius: Look.corners),
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                  child: Text(
                    termKey.title,
                    style: theme.textTheme.bodySmall?.copyWith(color: scheme.onInverseSurface),
                  ),
                ),
              ),
              const SizedBox(height: 6),
              Material(
                color: Colors.transparent,
                elevation: 6,
                shape: const StadiumBorder(),
                child: KeyPad(
                  children: [KeyPadButton.term(termKey, onTap: () {})],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
