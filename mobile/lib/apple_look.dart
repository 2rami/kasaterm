import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';

import 'glass.dart';
import 'look.dart';

/// 아이폰·아이패드는 iOS 기본 부품을 입고, 안드로이드는 Material 그대로다(design.md 「iOS 부품」).
/// 테마의 platform 을 보므로 시험에서는 `debugDefaultTargetPlatformOverride` 로 고른다.
bool isApple(BuildContext context) => Theme.of(context).platform == TargetPlatform.iOS;

/// 확인 창을 띄운다 — iOS 는 iOS 경고 창의 나타나기(살짝 커지며 흐려짐)와 바깥 눌러 닫기 없음을 따른다.
/// 창 모양은 [builder] 의 `ModalLook(child: AlertDialog(…))` 을 ModalLook 이 iOS 경고 창으로 바꾼다.
Future<T?> showAppAlert<T>(BuildContext context, {required WidgetBuilder builder, bool dismissible = true}) =>
    isApple(context)
        ? showCupertinoDialog<T>(context: context, builder: builder, barrierDismissible: false)
        : showDialog<T>(context: context, builder: builder, barrierDismissible: dismissible);

/// 고르기 목록 시트의 한 줄.
class SheetAct<T> {
  const SheetAct(this.label, {required this.value, this.icon, this.destructive = false, this.primary = false});

  final String label;
  final T value;
  final IconData? icon;
  final bool destructive;
  final bool primary;
}

/// 할 일 고르기 — iOS 는 아래에서 올라오는 iOS 동작 시트(맨 아래 따로 「취소」), 안드로이드는 목록 시트.
Future<T?> showActionPicker<T>(
  BuildContext context, {
  String? title,
  String? message,
  required List<SheetAct<T>> actions,
  String cancel = '취소',
}) {
  if (isApple(context)) {
    return showCupertinoModalPopup<T>(
      context: context,
      builder: (context) => CupertinoActionSheet(
        title: title == null ? null : Text(title),
        message: message == null ? null : Text(message),
        actions: [
          for (final a in actions)
            CupertinoActionSheetAction(
              isDefaultAction: a.primary,
              isDestructiveAction: a.destructive,
              onPressed: () => Navigator.pop(context, a.value),
              child: Text(a.label),
            ),
        ],
        cancelButton: CupertinoActionSheetAction(
          onPressed: () => Navigator.pop(context),
          child: Text(cancel),
        ),
      ),
    );
  }
  return showModalBottomSheet<T>(
    context: context,
    showDragHandle: true,
    builder: (context) {
      final scheme = Theme.of(context).colorScheme;
      return SafeArea(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (title != null)
              Padding(
                padding: const EdgeInsets.fromLTRB(20, 0, 20, 8),
                child: Text(title, style: Theme.of(context).textTheme.titleMedium),
              ),
            for (final a in actions)
              ListTile(
                leading: a.icon == null ? null : Icon(a.icon, color: a.destructive ? scheme.error : null),
                title: Text(a.label, style: a.destructive ? TextStyle(color: scheme.error) : null),
                onTap: () => Navigator.pop(context, a.value),
              ),
          ],
        ),
      );
    },
  );
}

/// 하나 고르기 분할 — iOS 는 미끄러지는 iOS 분할(글자만), 안드로이드는 알약 분할 단추.
class ChoiceSegments<T extends Object> extends StatelessWidget {
  const ChoiceSegments({
    super.key,
    required this.segments,
    required this.selected,
    required this.onChanged,
    this.showSelectedIcon = true,
  });

  final List<ButtonSegment<T>> segments;
  final T selected;
  final ValueChanged<T> onChanged;
  final bool showSelectedIcon;

  @override
  Widget build(BuildContext context) {
    if (isApple(context)) {
      return CupertinoSlidingSegmentedControl<T>(
        groupValue: selected,
        onValueChanged: (v) {
          if (v != null) onChanged(v);
        },
        children: {
          for (final s in segments)
            s.value: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
              child: s.label ?? s.icon ?? const SizedBox.shrink(),
            ),
        },
      );
    }
    return SegmentedButton<T>(
      showSelectedIcon: showSelectedIcon,
      segments: segments,
      selected: {selected},
      onSelectionChanged: (v) => onChanged(v.single),
    );
  }
}

/// 앱바 오른쪽 단추의 모양 — iOS 는 유리 동그라미(36, [barIcon])라 뒤로 단추와 한 줄로 맞는다. 단추 자체는 바탕 없이
/// 원 크기만 잡는다. 안드로이드는 `null`(보통 아이콘 단추). 앱바의 펼침 메뉴 단추(`PopupMenuButton.style`)도 이것을 쓴다.
ButtonStyle? barButtonStyle(BuildContext context) {
  if (!isApple(context)) return null;
  return IconButton.styleFrom(
    shape: const CircleBorder(),
    backgroundColor: Colors.transparent,
    disabledBackgroundColor: Colors.transparent,
    highlightColor: Colors.transparent,
    fixedSize: const Size.square(Look.appleBarButton),
    minimumSize: const Size.square(Look.appleBarButton),
    padding: EdgeInsets.zero,
    iconSize: 19,
  );
}

/// 앱바 단추의 그림 — iOS 는 유리 동그라미에 담는다. `PopupMenuButton.icon` 에도 이것을 준다.
Widget barIcon(BuildContext context, Widget icon) => isApple(context) ? GlassDisc(child: icon) : icon;

/// 탭 화면(방·문서·설정)의 큰 이름. 왼쪽에 붙고, 밀어 연 화면의 가운데 작은 제목과 갈린다.
TextStyle? tabTitleStyle(BuildContext context) =>
    Theme.of(context).textTheme.titleLarge?.copyWith(fontSize: 22, fontWeight: FontWeight.w700);

/// 탭 화면의 머리줄.
/// [back] 이면 밀어 연 화면이라 뒤로 단추가 앞에 선다.
AppBar tabAppBar(BuildContext context, {required Widget title, List<Widget> actions = const [], bool back = false}) => AppBar(
  backgroundColor: Colors.transparent,
  // 떠 있는 설정창은 뒤로 단추를 저절로 달지 않는다 — 닫기는 [actions] 가 맡는다.
  automaticallyImplyLeading: back,
  centerTitle: false,
  titleSpacing: back && (ModalRoute.of(context)?.canPop ?? false) ? 4 : Look.pagePad,
  title: DefaultTextStyle.merge(style: tabTitleStyle(context), child: title),
  actions: [...actions, const SizedBox(width: 6)],
);

/// 앱바 `actions` 의 아이콘 단추 — 모양은 [barButtonStyle]·[barIcon].
class BarButton extends StatelessWidget {
  const BarButton({super.key, required this.icon, required this.onPressed, this.tooltip, this.color});

  final Widget icon;
  final VoidCallback? onPressed;
  final String? tooltip;
  final Color? color;

  @override
  Widget build(BuildContext context) {
    // 원(36)은 누름 영역(48) 가운데에 앉아 이웃 원과 12 씩 떨어진다 — 따로 띄우지 않는다.
    return IconButton(
      tooltip: tooltip,
      onPressed: onPressed,
      color: color,
      style: barButtonStyle(context),
      icon: barIcon(context, icon),
    );
  }
}

/// 입력줄을 감싸는 판 — iOS 는 Rex 처럼 화면 위에 떠 있는 둥근 유리 카드(글칸이 위, 단추 줄이 아래), 안드로이드는 [child]
/// 그대로. 카드 안의 글칸은 밑줄·채움 없이 쓴다([composerField]).
class ComposerCard extends StatelessWidget {
  const ComposerCard({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(10, 4, 10, 8),
    child: Glass(
      radius: BorderRadius.circular(22),
      child: Padding(padding: const EdgeInsets.fromLTRB(6, 2, 6, 6), child: child),
    ),
  );
}

/// [ComposerCard] 안 글칸의 꾸밈 — 판이 테두리라 칸은 비워 둔다.
InputDecoration composerField(String hint) => InputDecoration(
  hintText: hint,
  filled: false,
  border: InputBorder.none,
  enabledBorder: InputBorder.none,
  focusedBorder: InputBorder.none,
  disabledBorder: InputBorder.none,
  isDense: true,
  contentPadding: const EdgeInsets.fromLTRB(10, 12, 10, 8),
);
