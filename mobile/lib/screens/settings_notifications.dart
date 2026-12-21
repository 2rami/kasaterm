import 'dart:async';

import 'package:flutter/material.dart';

import '../glyphs.dart';
import '../look.dart';
import '../push.dart';
import '../twins_loading.dart';
import 'controls.dart';

/// 설정 「알림」 — 데스크톱 「알림」의 짝. 이 폰이 알림을 받는지(iOS 허용)와 무엇이 어떤 소리로 오는지.
/// 소리·배지를 켜고 끄는 곳은 iOS 설정이라 여기서는 그리로 보낸다. iOS 설정에 다녀오면 다시 읽는다.
class NotificationSettingsScreen extends StatefulWidget {
  const NotificationSettingsScreen({super.key, this.permission = PushBridge.permission});

  /// 검사용 — iOS 허용 상태를 대신 준다.
  final Future<PushPermission?> Function() permission;

  @override
  State<NotificationSettingsScreen> createState() => _NotificationSettingsScreenState();
}

class _NotificationSettingsScreenState extends State<NotificationSettingsScreen> with WidgetsBindingObserver {
  late Future<PushPermission?> _permission = widget.permission();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) setState(() => _permission = widget.permission());
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return TwinBackdrop(
      child: Scaffold(
        backgroundColor: Colors.transparent,
        appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('알림')),
        body: ListView(
          padding: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.groupGap * 2),
          children: [
            SettingsGroup(
              title: '이 폰',
              children: [
                FutureBuilder<PushPermission?>(
                  future: _permission,
                  builder: (context, snap) {
                    final p = snap.data;
                    final known = snap.connectionState == ConnectionState.done && p != null;
                    return SettingsRow(
                      key: const Key('push-permission'),
                      icon: Glyphs.notifications_outlined,
                      title: '알림 허용',
                      subtitle: snap.connectionState != ConnectionState.done
                          ? '확인하는 중'
                          : p?.summary ?? '이 기기에서는 알림을 받지 않아요',
                      chevron: known,
                      onTap: known ? () => unawaited(PushBridge.openSettings()) : null,
                    );
                  },
                ),
              ],
            ),
            SettingsGroup(
              title: '오는 알림',
              children: [
                SettingsRow(icon: Glyphs.check_circle, title: '끝냈을 때', subtitle: '두 음 소리 · 보낸 학생 얼굴'),
                SettingsRow(
                  tone: 1,
                  icon: Glyphs.notifications_outlined,
                  title: '물어볼 때 · 허락이 필요할 때 · 막혔을 때',
                  subtitle: '올라가는 세 음 소리',
                ),
                SettingsRow(icon: Glyphs.link, title: '이 폰으로 연 페이지 · 카사브라우저 부탁', subtitle: '소리 없이'),
              ],
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(4, Look.groupTitleGap, 4, 0),
              child: Text(
                '소리와 배지는 iOS 설정에서 켜고 꺼요. 데스크톱의 알림은 그 기기 설정 「알림」에서 정해요.',
                style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
