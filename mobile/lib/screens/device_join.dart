import 'dart:async';

import 'package:flutter/material.dart';

import '../connection.dart';
import '../device_roster.dart';
import '../glyphs.dart';
import '../look.dart';
import '../machine_look.dart';
import '../relay_account.dart';
import 'controls.dart';

/// 로그인은 됐고 쓰던 기기의 「허락」을 기다리는 화면. 누르는 순간 저절로 넘어간다.
class WaitingForApproval extends StatelessWidget {
  const WaitingForApproval({super.key, required this.asked, required this.onLogout});

  final List<(String, bool)> asked;
  final VoidCallback onLogout;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final on = [for (final (name, online) in asked) if (online) name];
    final line = on.length > 1
        ? '${on.first} 외 ${on.length - 1}대에 물어봤어요'
        : on.isNotEmpty
        ? '${on.first}에 물어봤어요'
        : asked.isNotEmpty
        ? '${asked.first.$1}에서 카사텀을 켜 주세요'
        : null;
    return Column(
      children: [
        Container(
          width: 76,
          height: 76,
          decoration: BoxDecoration(color: scheme.primary, borderRadius: Look.cardCorners),
          child: Icon(Glyphs.pan_tool_alt_rounded, size: 38, color: scheme.onPrimary),
        ),
        const SizedBox(height: 20),
        Text('허락을 기다려요', style: theme.textTheme.titleLarge),
        const SizedBox(height: 8),
        Text(
          '로그인은 됐어요.\n원래 쓰던 기기에서 「허락」을 눌러 주세요.',
          textAlign: TextAlign.center,
          style: TextStyle(fontSize: Look.body, color: scheme.onSurfaceVariant),
        ),
        const SizedBox(height: 20),
        if (line != null)
          SettingsGroup(
            children: [
              SettingsRow(icon: on.isEmpty ? Glyphs.computer_outlined : Glyphs.laptop_outlined, title: line),
            ],
          ),
        const SizedBox(height: 20),
        SizedBox(
          width: double.infinity,
          child: FilledButton.tonal(onPressed: onLogout, child: const Text('다른 계정으로 로그인')),
        ),
      ],
    );
  }
}

class ApprovalWaitingBody extends StatelessWidget {
  const ApprovalWaitingBody({super.key, required this.connection});
  final ConnectionController connection;

  @override
  Widget build(BuildContext context) =>
      WaitingForApproval(asked: connection.asked ?? const [], onLogout: () => unawaited(connection.logout()));
}

/// 들어오려는 기기에게 답한다.
Future<void> answerDevice(BuildContext context, RosterDevice device, {DeviceJoins? joins}) async {
  final allow = await showDialog<bool>(
    context: context,
    builder: (context) => ModalLook(
      child: AlertDialog(
        title: Text('「${device.name}」 기기가 들어오려고 해요'),
        content: Text('${device.kindName} · ${agoText(device.waitingSince ?? 0)} 로그인\n내가 로그인한 기기면 허락해 주세요.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('거절')),
          FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('허락')),
        ],
      ),
    ),
  );
  if (allow != null && context.mounted) await _send(context, device, allow, joins ?? DeviceJoins.instance);
}

/// 들어와 있는 기기를 끊는다. 먼저 한 번 묻는다.
Future<void> cutDevice(BuildContext context, RosterDevice device, {DeviceJoins? joins}) async {
  final danger = Theme.of(context).colorScheme.error;
  final cut = await showDialog<bool>(
    context: context,
    builder: (context) => ModalLook(
      child: AlertDialog(
        title: Text('「${device.name}」 기기를 끊을까요?'),
        content: const Text('이 기기만 못 들어와요. 다른 기기는 그대로예요.'),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('취소')),
          TextButton(
            style: TextButton.styleFrom(foregroundColor: danger),
            onPressed: () => Navigator.pop(context, true),
            child: const Text('끊기'),
          ),
        ],
      ),
    ),
  );
  if (cut == true && context.mounted) await _send(context, device, false, joins ?? DeviceJoins.instance);
}

Future<void> _send(BuildContext context, RosterDevice device, bool allow, DeviceJoins joins) async {
  final messenger = ScaffoldMessenger.maybeOf(context);
  try {
    await joins.decide(device, allow);
  } on AccountException catch (e) {
    messenger?.showSnackBar(SnackBar(content: Text(e.message)));
  }
}

/// 설정 「연결 기기」의 두 묶음 — 문 앞에 선 기기와 이미 들어온 기기. 관문이 명단을 모르면 아무것도 세우지 않는다.
class DeviceRosterGroups extends StatelessWidget {
  DeviceRosterGroups({super.key, DeviceJoins? joins}) : joins = joins ?? DeviceJoins.instance;

  final DeviceJoins joins;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: joins,
    builder: (context, _) {
      final waiting = joins.waiting;
      final members = _members(joins.roster.devices);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (waiting.isNotEmpty)
            SettingsGroup(
              title: '새 기기',
              children: [
                for (final (i, d) in waiting.indexed)
                  SettingsRow(
                    key: Key('join-${d.id}'),
                    tone: i,
                    icon: _icon(d),
                    title: '「${d.name}」 기기가 들어오려고 해요',
                    subtitle: '${d.kindName} · ${agoText(d.waitingSince!)} 로그인',
                    chevron: true,
                    onTap: () => unawaited(answerDevice(context, d, joins: joins)),
                  ),
              ],
            ),
          if (members.isNotEmpty)
            SettingsGroup(
              title: '이 계정의 기기',
              footer: '누르면 그 기기만 끊을 수 있어요.',
              children: [
                for (final (i, d) in members.indexed)
                  SettingsRow(
                    key: Key('member-${d.id}'),
                    tone: i,
                    icon: _icon(d),
                    title: d.name,
                    subtitle: d.current ? '사용 중 · 이 기기' : (d.online ? '연결됨' : '${agoText(d.lastSeen)} 연결됨'),
                    onTap: d.current ? null : () => unawaited(cutDevice(context, d, joins: joins)),
                  ),
              ],
            ),
        ],
      );
    },
  );

  static IconData _icon(RosterDevice d) => d.desktop ? machineIcon(d.label) : Glyphs.smartphone_outlined;

  /// 폰은 로그인할 때마다 새 줄로 남는다 — 한 달 안에 온 것만, 같은 폰이면 마지막 것만.
  static List<RosterDevice> _members(List<RosterDevice> all) {
    final since = DateTime.now().millisecondsSinceEpoch ~/ 1000 - 30 * 24 * 3600;
    final seen = <String>{};
    final list = [...all]..sort((a, b) => b.lastSeen.compareTo(a.lastSeen));
    final kept = [
      for (final d in list)
        if (!d.waiting && (d.desktop || d.current || d.lastSeen > since) && (d.desktop || d.current || seen.add(d.machineId ?? d.id))) d,
    ];
    kept.sort((a, b) => (a.current ? 0 : a.desktop ? 1 : 2).compareTo(b.current ? 0 : b.desktop ? 1 : 2));
    return kept;
  }
}
