import 'dart:async';

import 'package:flutter/material.dart';

import '../connection.dart';
import '../device_roster.dart';
import '../glyphs.dart';
import '../home_fit.dart';
import '../look.dart';
import '../machine_look.dart';
import '../relay_account.dart';
import '../server.dart';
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

IconData deviceIcon(RosterDevice d) => d.desktop ? machineIcon(d.label) : Glyphs.smartphone_outlined;

/// 기기 한 줄의 지금 상태.
String deviceStatus(Server server, DeviceRoster roster, RosterDevice d) {
  if (d.current) return '사용 중 · 이 기기';
  final now = !d.online
      ? '${agoText(d.lastSeen)} 연결됨'
      : server.viaHomeOf('~${d.machineId}')
      ? '본진을 거쳐 연결됨'
      : '연결됨';
  return roster.home?.id == d.id ? '본진 · $now' : now;
}

/// 들어와 있는 기기를 끊는다. 먼저 한 번 묻는다. 끊었으면 true.
Future<bool> cutDevice(BuildContext context, RosterDevice device, {DeviceJoins? joins}) async {
  final danger = Theme.of(context).colorScheme.error;
  final cut = await showDialog<bool>(
    context: context,
    builder: (context) => ModalLook(
      child: AlertDialog(
        title: Text('「${device.name}」 기기를 끊을까요?'),
        content: Text(
          (joins ?? DeviceJoins.instance).roster.home?.id == device.id
              ? '이 기기는 못 들어오고 본진도 없어져요.'
              : '이 기기만 못 들어와요. 다른 기기는 그대로예요.',
        ),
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
  if (cut != true || !context.mounted) return false;
  return _send(context, device, false, joins ?? DeviceJoins.instance);
}

Future<bool> _send(BuildContext context, RosterDevice device, bool allow, DeviceJoins joins) async {
  final messenger = ScaffoldMessenger.maybeOf(context);
  try {
    await joins.decide(device, allow);
    return true;
  } on AccountException catch (e) {
    messenger?.showSnackBar(SnackBar(content: Text(e.message)));
    return false;
  }
}

/// 기기 하나 — 이어진 길, 본진으로 쓰기(docs/home-base.md), 끊기.
class DeviceDetailScreen extends StatefulWidget {
  const DeviceDetailScreen({super.key, required this.server, required this.device, required this.joins});

  final Server server;
  final RosterDevice device;
  final DeviceJoins joins;

  @override
  State<DeviceDetailScreen> createState() => _DeviceDetailScreenState();
}

class _DeviceDetailScreenState extends State<DeviceDetailScreen> {
  /// 아직 묻는 중이면 null.
  (HomeFit?,)? _fit;
  bool _busy = false;

  RosterDevice get _device => widget.joins.roster.devices.where((d) => d.id == widget.device.id).firstOrNull ?? widget.device;
  bool get _home => widget.joins.roster.home?.id == widget.device.id;

  @override
  void initState() {
    super.initState();
    if (widget.device.desktop && widget.joins.roster.homes) unawaited(_measure());
  }

  Future<void> _measure() async {
    HomeFit? fit;
    try {
      fit = await widget.server.homeFit('~${widget.device.machineId}');
    } catch (_) {}
    if (mounted) setState(() => _fit = (fit,));
  }

  Future<void> _choose(bool on) async {
    final messenger = ScaffoldMessenger.maybeOf(context);
    setState(() => _busy = true);
    try {
      await widget.joins.chooseHome(on ? _device : null);
    } on AccountException catch (e) {
      messenger?.showSnackBar(SnackBar(content: Text(e.message)));
    }
    if (mounted) setState(() => _busy = false);
  }

  Widget _homeRow() {
    final fit = _fit;
    final usable = _home || (_device.nodeId != null && (fit?.$1?.usable ?? false));
    final note = fit == null
        ? '재는 중이에요'
        : fit.$1?.note ?? (_device.online ? '카사텀을 업데이트하면 쓸 수 있어요' : '지금 꺼져 있어요');
    return SettingsRow(
      key: const Key('device-home'),
      icon: Glyphs.home_outlined,
      title: '본진으로 쓰기',
      subtitle: note,
      trailing: Switch.adaptive(value: _home, onChanged: usable && !_busy ? (on) => unawaited(_choose(on)) : null),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.joins, ?widget.server.routeChanges]),
    builder: (context, _) {
      final d = _device;
      final machine = '~${d.machineId}';
      final way = widget.server.pathOf(machine);
      final since = d.created == 0 ? null : DateTime.fromMillisecondsSinceEpoch(d.created * 1000);
      return SettingsBackdrop(
        child: Scaffold(
          backgroundColor: Colors.transparent,
          appBar: AppBar(backgroundColor: Colors.transparent, title: Text(d.name)),
          body: ListView(
            padding: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.groupGap * 2),
            children: [
              SettingsOverview(
                art: Icon(deviceIcon(d), size: 36, color: Theme.of(context).colorScheme.primary),
                title: d.name,
                detail: [
                  if (since != null) '${since.month}월 ${since.day}일에 추가',
                  deviceStatus(widget.server, widget.joins.roster, d),
                ].join(' · '),
              ),
              if (d.desktop)
                SettingsGroup(
                  footer: widget.joins.roster.homes ? '두 기기가 바로 안 이어지면 본진을 거쳐 이어져요. 본진은 전해 주기만 하고 화면 내용은 못 봐요.' : null,
                  children: [
                    SettingsRow(
                      icon: Glyphs.route_outlined,
                      title: '이어진 길',
                      value: switch (way) {
                        (true, final int ms) => '${widget.server.wayOf(machine)} ${ms}ms',
                        (true, null) => widget.server.wayOf(machine),
                        _ => d.online ? '관문 경유' : '안 이어짐',
                      },
                    ),
                    if (widget.joins.roster.homes) _homeRow(),
                  ],
                ),
              SettingsGroup(
                footer: '끊으면 이 기기만 못 들어와요. 다른 기기는 그대로예요.',
                children: [
                  SettingsRow(
                    key: const Key('device-cut'),
                    icon: Glyphs.link_off_rounded,
                    title: '이 기기 끊기',
                    danger: true,
                    onTap: () async {
                      final navigator = Navigator.of(context);
                      if (await cutDevice(context, d, joins: widget.joins) && navigator.mounted) navigator.pop();
                    },
                  ),
                ],
              ),
            ],
          ),
        ),
      );
    },
  );
}

/// 설정 「연결 기기」의 두 묶음 — 문 앞에 선 기기와 이미 들어온 기기. 관문이 명단을 모르면 아무것도 세우지 않는다.
class DeviceRosterGroups extends StatelessWidget {
  DeviceRosterGroups({super.key, required this.server, DeviceJoins? joins}) : joins = joins ?? DeviceJoins.instance;

  final Server server;
  final DeviceJoins joins;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([joins, ?server.routeChanges]),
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
              children: [
                for (final (i, d) in members.indexed)
                  SettingsRow(
                    key: Key('member-${d.id}'),
                    tone: i,
                    icon: _icon(d),
                    title: d.name,
                    subtitle: deviceStatus(server, joins.roster, d),
                    chevron: !d.current,
                    onTap: d.current
                        ? null
                        : () => Navigator.of(context).push(
                            MaterialPageRoute<void>(builder: (_) => DeviceDetailScreen(server: server, device: d, joins: joins)),
                          ),
                  ),
              ],
            ),
        ],
      );
    },
  );

  static IconData _icon(RosterDevice d) => deviceIcon(d);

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
