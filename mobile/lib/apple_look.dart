import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';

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
