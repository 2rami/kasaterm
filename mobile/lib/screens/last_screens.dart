import 'dart:async';

import 'package:flutter/material.dart';

import '../apple_look.dart';
import '../conversation.dart';
import '../glyphs.dart';
import '../last_screen.dart';
import '../look.dart';
import '../old_saves.dart';
import '../server.dart';
import '../term_session.dart';
import '../twins_loading.dart';
import 'controls.dart';
import 'conversation_view.dart';
import 'offline_hub.dart';

final _reading = <String, int>{};

/// 이 연결의 마지막 화면을 읽는 중인가 — 다시 붙을 때 읽던 화면을 닫지 않게 본다.
bool readingLastScreen(String scope) => (_reading[scope] ?? 0) > 0;

String _size(int bytes) =>
    bytes < 1 << 20 ? '${(bytes / 1024).ceil()} KB' : '${(bytes / (1 << 20)).toStringAsFixed(1)} MB';

/// 연결이 끝나면(로그아웃) 닫히고, 읽는 동안을 [readingLastScreen] 에 알린다.
mixin _Reading<T extends StatefulWidget> on State<T> {
  Server get server;
  late final String _scope = server.resumeScope;

  @override
  void initState() {
    super.initState();
    _reading.update(_scope, (n) => n + 1, ifAbsent: () => 1);
    server.addCloseListener(_closed);
  }

  void _closed() {
    if (mounted) setState(() {});
  }

  @override
  void dispose() {
    server.removeCloseListener(_closed);
    _reading.update(_scope, (n) => n - 1);
    super.dispose();
  }

  Widget get ended => const Center(child: Text('현재 계정의 연결이 종료됐어요.'));
}

void openLastScreens(BuildContext context, Server server, {Server? live}) => unawaited(
  Navigator.of(context).push(
    MaterialPageRoute<void>(
      settings: const RouteSettings(name: 'last-screens'),
      builder: (_) => LastScreensScreen(server: server, live: live),
    ),
  ),
);

/// 이 폰에서 본 대화들의 마지막 화면 목록.
class LastScreensScreen extends StatefulWidget {
  const LastScreensScreen({super.key, required this.server, this.live, this.oldSaves});

  final Server server;

  /// 지금 닿는 연결 — 예전 저장본의 원본이 남아 있는지 묻는다. 끊겼으면 null.
  final Server? live;
  final OldSaves? oldSaves;

  @override
  State<LastScreensScreen> createState() => _LastScreensScreenState();
}

class _LastScreensScreenState extends State<LastScreensScreen> with _Reading {
  @override
  Server get server => widget.server;

  late final _screens = LastScreens.of(server);
  late final OldSaves? _old = widget.oldSaves ?? openOldSaves(server.resumeScope);
  List<LastScreen>? _rows;
  List<OldSave> _saves = const [];
  ({List<OldSave> gone, int unknown})? _origin;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load() async {
    final rows = await _screens.list();
    final saves = await _old?.list() ?? const <OldSave>[];
    if (!mounted) return;
    setState(() {
      _rows = rows;
      _saves = saves;
    });
    final live = widget.live;
    if (saves.isEmpty || live == null) return;
    final origin = await findGone(live, saves);
    if (mounted) setState(() => _origin = origin);
  }

  Future<void> _open(LastScreen row) async {
    final screen = await _screens.read(row.surfaceKey);
    if (!mounted || screen == null) return;
    await Navigator.of(context).push(lastScreenRoute(server, screen));
  }

  Future<void> _clearOld(({List<OldSave> gone, int unknown}) origin) async {
    final ok = await showAppAlert<bool>(
      context,
      builder: (context) => ModalLook(
        child: AlertDialog(
          title: const Text('예전 저장본을 비울까요?'),
          content: SingleChildScrollView(
            child: Text([
              '대화마다 마지막 화면만 남기고 비워요.',
              if (origin.gone.isEmpty && origin.unknown == 0) '모두 원본이 기기에 있어요.',
              if (origin.unknown > 0) '${origin.unknown}개는 기기가 꺼져 있어 원본이 있는지 확인하지 못했어요.',
              if (origin.gone.isNotEmpty) ...[
                '아래 ${origin.gone.length}개는 원본을 찾지 못했어요. 비우면 앞부분을 다시 볼 수 없어요.',
                for (final s in origin.gone) '· ${s.displayTitle}',
              ],
            ].join('\n')),
          ),
          actions: [
            TextButton(autofocus: true, onPressed: () => Navigator.pop(context, false), child: const Text('그대로 두기')),
            FilledButton(onPressed: () => Navigator.pop(context, true), child: const Text('비우기')),
          ],
        ),
      ),
    );
    if (ok != true || !mounted) return;
    for (final save in _saves) {
      if (save.surfaceKey.isEmpty || await _screens.read(save.surfaceKey) != null) continue;
      try {
        final whole = Conversation(archived: true)..restore([(await _old!.read(save), true)], next: save.offset, source: save.source);
        await _screens.put(LastScreen(
          surfaceKey: save.surfaceKey,
          name: save.name,
          title: save.title,
          harness: save.harness,
          cwd: save.cwd,
          source: save.source,
          offset: save.offset,
          seenAt: save.updatedAt,
          pieces: whole.tail(LastScreens.maxChars),
        ));
      } catch (_) {
        if (!mounted) return;
        ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('「${save.displayTitle}」의 마지막 화면을 옮기지 못해 비우지 않았어요.')));
        return;
      }
    }
    await _old?.clear();
    if (!mounted) return;
    setState(() => _origin = null);
    await _load();
  }

  String get _originText {
    if (widget.live == null) return '기기에 연결되면 원본이 남아 있는지 확인해요.';
    final origin = _origin;
    if (origin == null) return '원본이 기기에 남아 있는지 확인하는 중이에요.';
    return [
      origin.gone.isEmpty ? '원본을 못 찾은 대화 없음' : '원본을 못 찾은 대화 ${origin.gone.length}개',
      if (origin.unknown > 0) '기기가 꺼져 확인 못 한 대화 ${origin.unknown}개',
    ].join(' · ');
  }

  @override
  Widget build(BuildContext context) {
    final rows = _rows;
    final origin = _origin;
    return Scaffold(
      appBar: AppBar(title: const Text('마지막으로 본 대화')),
      body: server.isClosed
          ? ended
          : rows == null
          ? const TwinsLoading()
          : SafeArea(
              child: ListView(
                padding: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.groupGap * 2),
                children: [
                  Text(
                    '대화마다 마지막으로 본 화면 하나를 이 폰에 남겨요. 앞부분은 기기가 연결됐을 때 볼 수 있어요.',
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                  if (rows.isEmpty)
                    const Padding(padding: EdgeInsets.all(Look.pagePad), child: Center(child: Text('아직 본 대화가 없어요.')))
                  else
                    SettingsGroup(
                      children: [
                        for (final (i, row) in rows.indexed)
                          SettingsRow(
                            tone: i,
                            icon: Glyphs.forum_outlined,
                            title: row.displayTitle,
                            subtitle: [if (row.name.isNotEmpty) row.name, lastSeenLabel(row.seenAt)].join(' · '),
                            onTap: () => unawaited(_open(row)),
                          ),
                      ],
                    ),
                  if (_saves.isNotEmpty)
                    SettingsGroup(
                      title: '예전 저장본',
                      children: [
                        SettingsRow(
                          key: const Key('old-saves'),
                          icon: Glyphs.inventory_2_rounded,
                          title: '통째로 저장해 둔 대화 ${_saves.length}개 · ${_size(_saves.fold(0, (n, s) => n + s.bytes))}',
                          subtitle: _originText,
                          onTap: origin == null ? null : () => unawaited(_clearOld(origin)),
                          chevron: origin != null,
                        ),
                      ],
                    ),
                ],
              ),
            ),
    );
  }
}

Route<void> lastScreenRoute(Server server, LastScreen screen) => MaterialPageRoute<void>(
  settings: const RouteSettings(name: 'last-screen'),
  builder: (_) => LastScreenView(server: server, screen: screen),
);

/// 마지막으로 본 화면 — 읽기만 한다.
class LastScreenView extends StatefulWidget {
  const LastScreenView({super.key, required this.server, required this.screen});

  final Server server;
  final LastScreen screen;

  @override
  State<LastScreenView> createState() => _LastScreenViewState();
}

class _LastScreenViewState extends State<LastScreenView> with _Reading {
  @override
  Server get server => widget.server;

  late final _conversation = Conversation(archived: true)
    ..restore(widget.screen.pieces, next: widget.screen.offset, source: widget.screen.source);
  late final _pane = Pane(
    id: 'last-${widget.screen.surfaceKey}',
    name: widget.screen.name,
    title: widget.screen.title,
    status: 'idle',
    window: 0,
    cwd: widget.screen.cwd,
    harness: widget.screen.harness,
  );
  late final _session = TermSession(server, _pane)..pause();

  @override
  void dispose() {
    _session.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text(widget.screen.displayTitle, maxLines: 1, overflow: TextOverflow.ellipsis)),
    body: server.isClosed
        ? ended
        : SafeArea(
            child: Column(
              children: [
                Padding(
                  padding: const EdgeInsets.symmetric(horizontal: Look.pagePad, vertical: Look.groupTitleGap),
                  child: Text(
                    '마지막으로 본 화면 · ${lastSeenLabel(widget.screen.seenAt)}\n읽기 전용이에요. 이어서 보고 답하는 건 기기가 연결되면 할 수 있어요.',
                    textAlign: TextAlign.center,
                    style: Theme.of(context).textTheme.bodySmall,
                  ),
                ),
                Expanded(
                  child: SelectionArea(
                    child: ConversationView(
                      server: server,
                      pane: _pane,
                      session: _session,
                      accent: Theme.of(context).colorScheme.primary,
                      onTerminal: () {},
                      conversation: _conversation,
                      readOnly: true,
                      active: false,
                    ),
                  ),
                ),
              ],
            ),
          ),
  );
}
