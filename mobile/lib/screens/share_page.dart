import 'dart:async';

import 'package:flutter/material.dart';

import '../glyphs.dart';
import '../look.dart';
import '../server.dart';
import '../share_link.dart';
import '../twins_loading.dart';
import 'controls.dart';
import 'hub.dart';
import 'terminal.dart';

/// 링크로 연 쪽 — 숫자를 맞춰 보는 동안, 보는 동안, 닫힌 뒤(design.md 「링크로 보기」).
class SharePage extends StatefulWidget {
  const SharePage({super.key, required this.line, this.onTokens});

  final ShareLine line;

  /// 컴퓨터가 쓰는 색을 받으면 앱 전체에 입힌다.
  final void Function(DesignTokens tokens)? onTokens;

  @override
  State<SharePage> createState() => _SharePageState();
}

class _SharePageState extends State<SharePage> {
  late final Server _server = Server(ShareLine.root, client: widget.line.client, share: widget.line.access);
  Pane? _pane;
  bool _asked = false;
  String? _error;

  ShareAccess get _access => widget.line.access;

  @override
  void initState() {
    super.initState();
    _access.addListener(_changed);
    _changed();
  }

  @override
  void dispose() {
    _access.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (_access.stage == ShareStage.open && !_asked) unawaited(_enter());
    // 칸 화면이 위에 떠 있어도 닫힌 것은 곧바로 보여야 한다.
    if (_access.stage == ShareStage.over && mounted) Navigator.of(context).popUntil((route) => route.isFirst);
  }

  Future<void> _enter() async {
    _asked = true;
    unawaited(_server.designTokens().then((tokens) {
      if (tokens != null) widget.onTokens?.call(tokens);
    }));
    if (_access.wide) return;
    try {
      final panes = await _server.panes();
      if (mounted) setState(() => _pane = panes.firstOrNull);
    } on ServerException catch (e) {
      _asked = false;
      if (mounted) setState(() => _error = e.message);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _access,
    builder: (context, _) {
      if (_access.stage == ShareStage.over) return ShareNotice.over(_access.why);
      if (!_access.opened) {
        return _access.stage == ShareStage.waiting
            ? ShareNumber(number: _access.number ?? 0)
            : const Scaffold(body: TwinsLoading(label: '컴퓨터에 붙는 중'));
      }
      if (_access.wide) return HubScreen(server: _server, onChangeAddress: () async {});
      if (_pane case final pane?) return TerminalScreen(server: _server, pane: pane);
      return Scaffold(
        body: _error == null
            ? const TwinsLoading(label: '화면을 받는 중')
            : Center(child: ErrorBand(text: _error!, onRetry: () {
                setState(() => _error = null);
                unawaited(_enter());
              })),
      );
    },
  );
}

/// 허락 전 — 컴퓨터에 뜬 숫자와 맞춰 볼 두 자리만 크게 둔다.
class ShareNumber extends StatelessWidget {
  const ShareNumber({super.key, required this.number});

  final int number;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return _Centered(children: [
      Text('$number', style: theme.textTheme.titleLarge?.copyWith(fontSize: 96, fontWeight: FontWeight.w700, height: 1.1)),
      const SizedBox(height: 28),
      Text('컴퓨터에서 허락해 주세요', style: theme.textTheme.titleLarge, textAlign: TextAlign.center),
      const SizedBox(height: 8),
      Text('컴퓨터에 뜬 숫자와 같은지 보고 누르세요.\n허락하기 전에는 아무것도 안 보여요.',
          style: theme.textTheme.bodyMedium?.copyWith(color: theme.colorScheme.onSurfaceVariant), textAlign: TextAlign.center),
    ]);
  }
}

class ShareNotice extends StatelessWidget {
  const ShareNotice({super.key, required this.title, required this.text});

  factory ShareNotice.over(String why) => switch (why) {
    'taken' => const ShareNotice(title: '다른 폰이 먼저 열었어요', text: '링크 하나는 처음 연 폰에서만 보여요.\n컴퓨터에서 새 링크를 받아 주세요.'),
    'refused' => const ShareNotice(title: '컴퓨터에서 거절했어요', text: '다시 보려면 컴퓨터에서 새 링크를 받아 주세요.'),
    'gone' => const ShareNotice(title: '컴퓨터에 닿지 못했어요', text: '링크가 닫혔거나 컴퓨터가 꺼져 있어요.\n컴퓨터에서 새 링크를 받아 주세요.'),
    _ => const ShareNotice(title: '닫힌 링크예요', text: '시간이 지났거나 컴퓨터에서 닫았어요.\n컴퓨터에서 새 링크를 받아 주세요.'),
  };

  final String title;
  final String text;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return _Centered(children: [
      Container(
        width: 88,
        height: 88,
        decoration: BoxDecoration(color: scheme.surfaceContainerHigh, borderRadius: BorderRadius.circular(24)),
        child: Icon(Glyphs.lock_outlined, size: 40, color: scheme.onSurfaceVariant),
      ),
      const SizedBox(height: 28),
      Text(title, style: theme.textTheme.titleLarge, textAlign: TextAlign.center),
      const SizedBox(height: 8),
      Text(text, style: theme.textTheme.bodyMedium?.copyWith(color: scheme.onSurfaceVariant), textAlign: TextAlign.center),
    ]);
  }
}

class _Centered extends StatelessWidget {
  const _Centered({required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Scaffold(
    body: SafeArea(child: Center(child: Padding(
      padding: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, 80),
      child: Column(mainAxisSize: MainAxisSize.min, children: children),
    ))),
  );
}

/// 「보기만」 — 이 링크로 할 수 있는 만큼.
class ShareBadge extends StatelessWidget {
  const ShareBadge(this.access, {super.key});

  final ShareAccess access;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: access,
    builder: (context, _) {
      final scheme = Theme.of(context).colorScheme;
      final tone = access.reply || access.touch ? scheme.primary : scheme.onSurfaceVariant;
      return Container(
        padding: const EdgeInsets.symmetric(horizontal: Look.chipPadX, vertical: 4),
        decoration: BoxDecoration(color: tone.withValues(alpha: 0.14), borderRadius: BorderRadius.circular(99)),
        child: Text(
          access.touch ? '입력까지' : access.reply ? '답하기까지' : '보기만',
          style: Theme.of(context).textTheme.labelMedium?.copyWith(color: tone),
        ),
      );
    },
  );
}

/// 입력줄 자리 — 못 하는 까닭과 켜는 곳을 말한다.
class ShareLocked extends StatelessWidget {
  const ShareLocked(this.text, {super.key});

  final String text;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(Look.pagePad, 8, Look.pagePad, 12),
      child: Container(
        width: double.infinity,
        height: Look.tap,
        alignment: Alignment.center,
        decoration: BoxDecoration(color: theme.colorScheme.surfaceContainerHigh, borderRadius: BorderRadius.circular(Look.tap / 2)),
        child: Text(text, style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant)),
      ),
    );
  }
}
