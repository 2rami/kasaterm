import 'package:flutter/material.dart';

import '../app_icon.dart';
import '../look.dart';
import '../twins_loading.dart';
import '../glyphs.dart';

class AppIconSettingsScreen extends StatefulWidget {
  const AppIconSettingsScreen({super.key, required this.sync});
  final PhoneAppIconSync sync;

  @override
  State<AppIconSettingsScreen> createState() => _AppIconSettingsScreenState();
}

class _AppIconSettingsScreenState extends State<AppIconSettingsScreen> {
  bool _changing = false;

  Future<void> _choose(AppIcon icon) async {
    setState(() => _changing = true);
    try {
      await widget.sync.choose(icon);
    } finally {
      if (mounted) setState(() => _changing = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final sync = widget.sync;
    return TwinBackdrop(
      child: Scaffold(
        backgroundColor: Colors.transparent,
        appBar: AppBar(
          backgroundColor: Colors.transparent,
          title: const Text('앱 아이콘'),
        ),
        body: ListenableBuilder(
          listenable: Listenable.merge([sync.selected, sync.syncNote]),
          builder: (context, _) => ListView(
            padding: const EdgeInsets.all(Look.pagePad),
            children: [
              Text(
                sync.account == null
                    ? '이 폰의 앱 아이콘을 고르세요.'
                    : '같은 계정의 모든 기기에서 고른 아이콘을 함께 써요.',
                style: theme.textTheme.bodyMedium,
              ),
              const SizedBox(height: Look.rowGap),
              Text(
                '강조색은 PC에서 기기 강조색으로, 폰에서는 고정 파란색으로 표시해요.',
                style: theme.textTheme.bodySmall,
              ),
              if (sync.syncNote.value case final note?) ...[
                const SizedBox(height: Look.cardGap),
                Text(
                  note,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: colors.error,
                  ),
                ),
              ],
              const SizedBox(height: Look.groupGap),
              GridView.builder(
                shrinkWrap: true,
                physics: const NeverScrollableScrollPhysics(),
                gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
                  maxCrossAxisExtent: 124,
                  mainAxisExtent: 124,
                  crossAxisSpacing: Look.cardGap,
                  mainAxisSpacing: Look.cardGap,
                ),
                itemCount: AppIcon.values.length,
                itemBuilder: (context, index) {
                  final icon = AppIcon.values[index];
                  final selected = sync.selected.value == icon;
                  return Semantics(
                    button: true,
                    selected: selected,
                    child: Material(
                      color: selected
                          ? colors.primary.withValues(alpha: 0.12)
                          : colors.surface,
                      shape: RoundedRectangleBorder(
                        borderRadius: Look.corners,
                        side: BorderSide(
                          color: selected ? colors.primary : colors.outline,
                        ),
                      ),
                      clipBehavior: Clip.antiAlias,
                      child: InkWell(
                        key: ValueKey('app-icon-${icon.key}'),
                        onTap: _changing ? null : () => _choose(icon),
                        child: Padding(
                          padding: const EdgeInsets.all(Look.radiusSm),
                          child: Column(
                            mainAxisAlignment: MainAxisAlignment.center,
                            children: [
                              Stack(
                                clipBehavior: Clip.none,
                                children: [
                                  ClipRRect(
                                    borderRadius: Look.corners,
                                    child: Image.asset(
                                      icon.asset,
                                      width: Look.accountArt,
                                      height: Look.accountArt,
                                    ),
                                  ),
                                  if (selected)
                                    Positioned(
                                      right: -4,
                                      bottom: -4,
                                      child: Icon(
                                        Glyphs.check_circle,
                                        color: colors.primary,
                                        size: Look.iconSize,
                                      ),
                                    ),
                                ],
                              ),
                              const SizedBox(height: Look.radiusSm),
                              Flexible(
                                child: Text(
                                  icon.label,
                                  textAlign: TextAlign.center,
                                  style: theme.textTheme.bodySmall,
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  );
                },
              ),
            ],
          ),
        ),
      ),
    );
  }
}
