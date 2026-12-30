import 'dart:io';

import 'package:flutter/material.dart';

import '../attachments.dart';
import '../device_wash.dart';
import '../glyphs.dart';
import '../hub_activity.dart';
import '../hub_model.dart';
import '../hub_prefs.dart';
import '../look.dart';
import '../pane_signal.dart';
import '../server.dart';
import '../wide_layout.dart';
import 'hub_devices.dart';
import 'hub_head.dart';
import 'hub_rooms.dart';

/// 다른 앱의 공유로 넘어온 것을 받을 칸 고르기. 방 화면과 같은 기기 줄·미니맵이라 늘 보던 자리에서 고른다 — 이름만 늘어놓던 때는
/// 같은 캐릭터가 여러 칸에 있으면 어느 칸인지 몰랐다. 셸·거울 칸은 사진·파일을 받을 입력상자가 없어 흐리게 두고 눌리지 않는다.
/// 고르면 그 칸을 돌려준다 — 여기서 보내지지 않고, 그 칸의 입력줄에 붙기만 한다(docs/phone-attachments.md).
class ShareTargetScreen extends StatefulWidget {
  const ShareTargetScreen({super.key, required this.server, required this.drop, this.prefs});

  final Server server;
  final SharedDrop drop;
  final HubPrefs? prefs;

  @override
  State<ShareTargetScreen> createState() => _ShareTargetScreenState();
}

class _ShareTargetScreenState extends State<ShareTargetScreen> {
  late final _model = HubModel(widget.server, prefs: widget.prefs);

  /// 여기서 고른 기기. 방 화면이 펴 둔 기기는 바꾸지 않는다.
  String? _device;

  static bool _takes(Pane p) => !p.isShell && !p.isWebShell && !p.closed && p.mirrorOf == null;

  @override
  void initState() {
    super.initState();
    _model.start();
  }

  @override
  void dispose() {
    _model.dispose();
    super.dispose();
  }

  HubSection? get _shown =>
      _model.orderedSections.where((s) => (s.machine ?? '') == _device).firstOrNull ?? _model.shown;

  void _pick(Pane p) => Navigator.pop(context, p);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _model,
    builder: (context, _) {
      final devices = hubDeviceTabs(_model);
      final shown = _shown;
      final key = shown?.machine ?? '';
      final color = devices.length < 2 ? null : devices.where((d) => d.key == key && d.online).firstOrNull?.color;
      return DeviceWash(
        tint: color,
        child: UnseenDone(
          panes: unseenDone(_model.sections, _model.notes),
          child: Builder(
            builder: (context) => Scaffold(
              appBar: AppBar(title: const Text('어디에 붙일까요')),
              body: ListView(
                padding: EdgeInsets.fromLTRB(Look.pagePad, 4, Look.pagePad, Look.groupGap + MediaQuery.paddingOf(context).bottom),
                children: [
                  _Parcel(widget.drop),
                  const SizedBox(height: Look.cardGap),
                  if (devices.length > 1)
                    HubDeviceTabs(
                      devices: devices,
                      shown: key,
                      onPick: (k) => setState(() => _device = k),
                      onOrder: (_) {},
                    ),
                  ..._rooms(context, shown),
                ],
              ),
            ),
          ),
        ),
      );
    },
  );

  List<Widget> _rooms(BuildContext context, HubSection? s) {
    if (s == null) {
      return [
        Padding(
          padding: const EdgeInsets.only(top: 80),
          child: Center(
            child: _model.error == null
                ? const CircularProgressIndicator.adaptive()
                : Text(_model.error!, textAlign: TextAlign.center),
          ),
        ),
      ];
    }
    final rooms = [
      if (s.online)
        for (final room in _model.orderedRooms(s))
          if (room.visible(_model.view.hidden) case final seen when seen.panes.any(_takes)) seen,
    ];
    if (rooms.isEmpty) {
      return [
        Padding(
          padding: const EdgeInsets.only(top: 80),
          child: Center(child: Text(s.online ? '이 기기에는 받을 칸이 없어요' : '지금 닿지 않는 기기예요')),
        ),
      ];
    }
    return [
      Masonry(
        children: [
          for (final room in rooms)
            HubRoomBlock(
              server: widget.server,
              room: room,
              list: _model.view.list,
              onOpen: _pick,
              wrapPane: (p, cell) => _takes(p)
                  ? cell
                  : IgnorePointer(child: Opacity(opacity: 0.35, child: cell)),
            ),
        ],
      ),
    ];
  }
}

/// 넘어온 것 — 사진은 작게 보이고, 나머지는 이름과 글로.
class _Parcel extends StatelessWidget {
  const _Parcel(this.drop);

  final SharedDrop drop;

  static const _thumb = 48.0;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final photos = drop.files.where((f) => f.image).toList();
    final files = drop.files.where((f) => !f.image).toList();
    final text = drop.text.trim().replaceAll(RegExp(r'\s+'), ' ');
    final title = [
      if (photos.isNotEmpty) '사진 ${photos.length}장',
      if (files.length == 1) files.single.name else if (files.isNotEmpty) '파일 ${files.length}개',
    ].join(' · ');
    return Container(
      padding: const EdgeInsets.all(10),
      decoration: TwinTone.of(context).cardBox(),
      child: Row(
        children: [
          for (final f in photos.take(3)) ...[
            ClipRRect(
              borderRadius: Look.smallCorners,
              child: Image.file(
                File(f.path),
                width: _thumb,
                height: _thumb,
                fit: BoxFit.cover,
                cacheWidth: (_thumb * MediaQuery.devicePixelRatioOf(context)).round(),
                errorBuilder: (_, _, _) => _Tile(Glyphs.image_outlined, scheme),
              ),
            ),
            const SizedBox(width: 6),
          ],
          if (photos.isEmpty) ...[
            _Tile(files.isEmpty ? Glyphs.link : Glyphs.description_outlined, scheme),
            const SizedBox(width: 6),
          ],
          const SizedBox(width: 5),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (title.isNotEmpty) Text(title, maxLines: 1, overflow: TextOverflow.ellipsis, style: theme.textTheme.bodyMedium),
                if (text.isNotEmpty)
                  Text(
                    text,
                    maxLines: title.isEmpty ? 2 : 1,
                    overflow: TextOverflow.ellipsis,
                    style: title.isEmpty
                        ? theme.textTheme.bodyMedium
                        : theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _Tile extends StatelessWidget {
  const _Tile(this.icon, this.scheme);

  final IconData icon;
  final ColorScheme scheme;

  @override
  Widget build(BuildContext context) => Container(
    width: _Parcel._thumb,
    height: _Parcel._thumb,
    decoration: BoxDecoration(color: scheme.onSurface.withValues(alpha: 0.08), borderRadius: Look.smallCorners),
    child: Icon(icon, size: 20, color: scheme.onSurfaceVariant),
  );
}
