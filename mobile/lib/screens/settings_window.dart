import 'package:flutter/material.dart';

import '../look.dart';
import '../wide_layout.dart';

/// 아이패드의 설정창 — 데스크톱처럼 뒤 화면을 두고 가운데 뜬다. 색·밝기를 고르면 뒤에서 바로 바뀌는 것이 보인다.
const _size = Size(940, 760);
const _margin = EdgeInsets.symmetric(horizontal: 32, vertical: 24);

/// 두 칸 설정이 둘레를 남기고 뜰 만한 화면인가. 허브 목록은 제 폭을 화면으로 알고 있어 창 크기를 직접 본다.
bool settingsFloats(BuildContext context) {
  final view = View.of(context);
  final size = view.physicalSize / view.devicePixelRatio;
  return size.shortestSide >= 600 && settingsSplit(size.width - _margin.horizontal);
}

Future<void> showSettingsWindow(BuildContext context, Widget Function(VoidCallback close) settings) => showDialog<void>(
  context: context,
  barrierLabel: '설정 닫기',
  // 뒤 화면의 색이 보여야 고른 색을 견준다 — 보통 대화상자보다 옅게 가린다.
  barrierColor: Colors.black.withValues(alpha: 0.28),
  builder: (context) {
    final theme = Theme.of(context);
    return Dialog(
      key: const Key('settings-window'),
      insetPadding: _margin,
      backgroundColor: theme.scaffoldBackgroundColor,
      clipBehavior: Clip.antiAlias,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(Look.dialogRadius),
        side: BorderSide(color: theme.colorScheme.outline),
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints.tight(_size),
        child: LayoutBuilder(
          builder: (context, box) => MediaQuery(
            data: MediaQuery.of(context).copyWith(size: box.biggest, padding: EdgeInsets.zero, viewPadding: EdgeInsets.zero),
            // 알림 띠가 뒤 허브에도 같이 뜨지 않게.
            child: ScaffoldMessenger(child: settings(() => Navigator.of(context).pop())),
          ),
        ),
      ),
    );
  },
);
