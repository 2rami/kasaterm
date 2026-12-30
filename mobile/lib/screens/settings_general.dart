import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../app_icon.dart';
import '../app_release.dart';
import '../release_notice.dart';
import '../glyphs.dart';
import '../look.dart';
import '../server.dart';
import 'controls.dart';
import 'last_screens.dart';
import 'settings_app_icon.dart';

/// 설정 「앱 일반」 — 데스크톱 「앱 일반」의 짝. 맨 위 버전 카드(새 버전 설치), 그 아래 앱 아이콘·지난 설치 기록.
class GeneralSettingsScreen extends StatelessWidget {
  const GeneralSettingsScreen({super.key, required this.server, required this.release, required this.trail});

  final Server server;
  final Future<AppRelease?> release;

  /// 새 버전 설치 기록 — 비었으면 줄을 안 세운다(빈 자리에 줄 사이 선만 남지 않게).
  final Future<List<String>> trail;

  @override
  Widget build(BuildContext context) =>
      FutureBuilder<List<String>>(future: trail, builder: (context, snap) => _page(context, snap.data ?? const []));

  Widget _page(BuildContext context, List<String> trail) {
    final rows = [
      if (appIconsSupported)
        ValueListenableBuilder<AppIcon>(
          valueListenable: phoneAppIconSync.selected,
          builder: (context, icon, _) => SettingsRow(
            key: const Key('app-icon'),
            icon: Glyphs.image_outlined,
            title: '앱 아이콘',
            value: icon.label,
            chevron: true,
            onTap: () => unawaited(
              Navigator.of(
                context,
              ).push(MaterialPageRoute<void>(builder: (_) => AppIconSettingsScreen(sync: phoneAppIconSync))),
            ),
          ),
        ),
      SettingsRow(
        key: const Key('last-screens'),
        tone: 1,
        icon: Glyphs.history,
        title: '마지막으로 본 대화',
        subtitle: '기기에 닿지 않을 때 읽을 수 있어요',
        chevron: true,
        onTap: () => openLastScreens(context, server, live: server),
      ),
      if (trail.isNotEmpty)
        SettingsRow(
          key: const Key('release-trail'),
          tone: 2,
          icon: Glyphs.receipt_long_outlined,
          title: '지난 설치 기록',
          subtitle: '${trail.length}줄 · 눌러서 복사하거나 데스크톱으로 보내요',
          chevron: true,
          onTap: () => unawaited(_showTrail(context, trail)),
        ),
    ];
    return SettingsBackdrop(
      child: Scaffold(
        backgroundColor: Colors.transparent,
        appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('앱 일반')),
        body: ListView(
          padding: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.groupGap * 2),
          children: [
            ReleaseCard(release: release, from: '설정 앱 일반'),
            SettingsGroup(title: '앱', children: rows),
          ],
        ),
      ),
    );
  }

  /// 새 버전 설치가 실기에서 어디까지 갔는지(`ReleaseTrail`) — 원인을 찾는 사람에게 넘길 수 있게 복사·데스크톱 보내기.
  Future<void> _showTrail(BuildContext context, List<String> trail) {
    final text = trail.join('\n');
    return showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (sheet) {
        final theme = Theme.of(sheet);
        void done(String msg) {
          Navigator.of(sheet).pop();
          ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(msg)));
        }

        return SafeArea(
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: MediaQuery.sizeOf(sheet).height * 0.8),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: SingleChildScrollView(
                    reverse: true,
                    padding: const EdgeInsets.fromLTRB(20, 0, 20, 8),
                    child: SelectableText(text, style: theme.textTheme.bodySmall?.copyWith(fontFamily: 'TermMono')),
                  ),
                ),
                ListTile(
                  leading: Icon(Glyphs.copy),
                  title: const Text('복사'),
                  onTap: () async {
                    await Clipboard.setData(ClipboardData(text: text));
                    done('설치 기록을 복사했어요');
                  },
                ),
                ListTile(
                  leading: Icon(Glyphs.desktop_mac_outlined),
                  title: const Text('데스크톱 클립보드로 보내기'),
                  onTap: () async {
                    try {
                      await server.clipboardPush(text);
                      done('데스크톱 클립보드로 보냈어요');
                    } on Object {
                      done('데스크톱에 못 보냈어요 — 복사해서 붙여 주세요');
                    }
                  },
                ),
              ],
            ),
          ),
        );
      },
    );
  }
}

/// 버전 카드 — 지금 앱 아이콘 · 「카사텀」 · 버전 상태, 새 버전이면 오른쪽 [설치]. 데스크톱 설정의 업데이트 카드처럼 상태 글은
/// 제자리에서 바뀐다(밀리지 않는다). 설정 첫 화면은 새 버전일 때만, 「앱 일반」은 늘 맨 위에 세운다.
class ReleaseCard extends StatelessWidget {
  const ReleaseCard({super.key = const Key('app-release'), required this.release, required this.from});

  final Future<AppRelease?> release;

  /// 설치 기록에 남길 누른 자리.
  final String from;

  @override
  Widget build(BuildContext context) => FutureBuilder<AppRelease?>(
    future: release,
    builder: (context, snap) {
      final theme = Theme.of(context);
      final r = snap.data;
      final fresh = r != null && r.newer;
      final status = snap.connectionState != ConnectionState.done
          ? '새 버전을 확인하는 중'
          : fresh
          ? '새 버전 ${r.version} (${r.build})'
          : kasaBuild.isEmpty
          ? '개발 설치 · 새 버전을 알리지 않아요'
          : '최신 버전 · 빌드 $kasaBuild';
      return Container(
        margin: const EdgeInsets.only(top: Look.groupGap),
        padding: const EdgeInsets.all(Look.settingPad),
        decoration: settingsCard(context),
        child: Row(
          children: [
            ReleaseIcon(
              size: Look.releaseArt,
              badge: fresh
                  ? ReleaseBadge.fresh
                  : r != null && kasaBuild.isNotEmpty
                  ? ReleaseBadge.latest
                  : null,
            ),
            const SizedBox(width: Look.cardPad),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text('카사텀', style: settingsTitle(context)),
                  const SizedBox(height: Look.rowGap),
                  AnimatedSwitcher(
                    duration: const Duration(milliseconds: 250),
                    child: Text(
                      status,
                      key: ValueKey(status),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: fresh ? theme.colorScheme.primary : theme.colorScheme.onSurfaceVariant,
                      ),
                    ),
                  ),
                ],
              ),
            ),
            if (fresh)
              ReleaseButton(
                key: const Key('release-install'),
                label: '업데이트',
                onPressed: () => unawaited(installRelease(context, r, from: from)),
              ),
          ],
        ),
      );
    },
  );
}
