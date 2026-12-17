import 'dart:async';

import 'package:flutter/material.dart';

import '../attachments.dart';
import '../look.dart';
import '../server.dart';
import '../student_art.dart';

/// 다른 앱의 공유로 넘어온 것을 받을 학생 고르기. 이 기계와 계정의 다른 기계의 학생을 기계별로 늘어놓는다 —
/// 셸 칸은 사진·파일을 받을 입력상자가 없어 뺀다. 고르면 그 학생을 돌려준다(docs/phone-attachments.md).
class ShareTargetScreen extends StatefulWidget {
  const ShareTargetScreen({super.key, required this.server, required this.drop});

  final Server server;
  final SharedDrop drop;

  @override
  State<ShareTargetScreen> createState() => _ShareTargetScreenState();
}

class _ShareTargetScreenState extends State<ShareTargetScreen> {
  List<(String, List<Pane>)>? _groups;
  String? _error;

  static bool _takes(Pane p) => !p.isShell && !p.isWebShell && !p.closed && p.mirrorOf == null;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    final server = widget.server;
    final groups = <(String, List<Pane>)>[];
    try {
      final results = await Future.wait<Object?>([
        server.panes(),
        server.me().then<Object?>((me) => me.machine).catchError((_) => null),
        server.machines().then<Object?>((m) => m).catchError((_) => const <Machine>[]),
      ]);
      final root = (results[0] as List<Pane>).where(_takes).toList();
      if (root.isNotEmpty) groups.add(((results[1] as String?) ?? '이 기계', root));
      for (final m in results[2] as List<Machine>) {
        if (!m.online) continue;
        var panes = m.panes;
        if (panes.isEmpty) {
          try {
            panes = await server.panes(machine: m.route);
          } on ServerException {
            continue;
          }
        }
        final takes = panes.where(_takes).toList();
        if (takes.isNotEmpty) groups.add((m.label, takes));
      }
    } on ServerException catch (e) {
      if (mounted) setState(() => _error = e.message);
      return;
    }
    if (mounted) setState(() => _groups = groups);
  }

  static String _folder(Pane p) => p.cwd.split('/').where((s) => s.isNotEmpty).lastOrNull ?? '';

  String get _summary {
    final drop = widget.drop;
    final photos = drop.files.where((f) => f.image).length;
    final files = drop.files.length - photos;
    final text = drop.text.trim().replaceAll(RegExp(r'\s+'), ' ');
    return [
      if (photos > 0) '사진 $photos장',
      if (files > 0) '파일 $files개',
      if (text.isNotEmpty) text.length > 40 ? '${text.substring(0, 40)}…' : text,
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final groups = _groups;
    return Scaffold(
      appBar: AppBar(title: const Text('누구에게 보낼까요')),
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(Look.pagePad, 4, Look.pagePad, 8),
            child: Text(
              _summary,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Look.sub, color: scheme.onSurfaceVariant),
            ),
          ),
          Expanded(
            child: _error != null
                ? Center(child: Text(_error!, textAlign: TextAlign.center))
                : groups == null
                ? const Center(child: CircularProgressIndicator.adaptive())
                : groups.isEmpty
                ? const Center(child: Text('받을 수 있는 학생이 없어요.'))
                : ListView(
                    children: [
                      for (final (label, panes) in groups) ...[
                        Padding(
                          padding: const EdgeInsets.fromLTRB(Look.pagePad, 16, Look.pagePad, 4),
                          child: Text(
                            label,
                            style: TextStyle(fontSize: Look.chip, fontWeight: FontWeight.w600, color: scheme.onSurfaceVariant),
                          ),
                        ),
                        for (final p in panes)
                          ListTile(
                            minTileHeight: Look.tap + 12,
                            leading: StudentFace(
                              server: widget.server,
                              slug: p.slug,
                              url: p.slug == null ? null : widget.server.avatar(p.slug!, machine: p.machine),
                              size: 36,
                            ),
                            title: Text(p.displayName, maxLines: 1, overflow: TextOverflow.ellipsis),
                            subtitle: _folder(p).isEmpty
                                ? null
                                : Text(_folder(p), maxLines: 1, overflow: TextOverflow.ellipsis),
                            onTap: () => Navigator.pop(context, p),
                          ),
                      ],
                    ],
                  ),
          ),
        ],
      ),
    );
  }
}
