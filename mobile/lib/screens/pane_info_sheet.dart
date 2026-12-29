import 'dart:async';

import 'package:flutter/material.dart';

import '../copy_notice.dart';
import '../look.dart';
import '../machine_look.dart';
import '../pane_signal.dart';
import '../plate.dart';
import '../my_prompts.dart';
import '../pane_info.dart';
import '../server.dart';
import '../shell_blocks.dart' show tildePath;
import '../status_style.dart';
import '../student_art.dart';
import '../apple_look.dart';
import 'conversation_view.dart' show toolIcon;
import 'dev_server.dart' show openShownLink;
import '../glyphs.dart';

/// 대화 보기 앱바의 칸 정보 단추가 여는 시트 — 누구의 칸이고 지금 어떤가(머리), 「지금」(사실과 도는 일)과 「내가 한 말」을 나눠 보인다.
/// 규칙 정본은 `docs/design.md` 「폰 Info 시트」.
Future<void> showPaneInfoSheet(
  BuildContext context, {
  required Server server,
  required Pane pane,
  required List<MyPrompt> Function() prompts,
  required ConversationJump jump,
  required VoidCallback onTerminal,
}) =>
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (_) => PaneInfoSheet(server: server, pane: pane, prompts: prompts, jump: jump, onTerminal: onTerminal),
    );

class PaneInfoSheet extends StatefulWidget {
  const PaneInfoSheet({
    super.key,
    required this.server,
    required this.pane,
    required this.prompts,
    required this.jump,
    required this.onTerminal,
  });

  final Server server;
  final Pane pane;
  final List<MyPrompt> Function() prompts;
  final ConversationJump jump;
  final VoidCallback onTerminal;

  @override
  State<PaneInfoSheet> createState() => _PaneInfoSheetState();
}

class _PaneInfoSheetState extends State<PaneInfoSheet> {
  FocusCard? _card;
  String? _issue;
  DateTime? _cardAt;
  bool _gone = false;
  Timer? _tick;
  Timer? _retry;
  Completer<void>? _wake;
  late final _checks = PromptChecks(widget.server.resumeScope);
  Set<String> _checked = const {};
  late final List<MyPrompt> _prompts = widget.prompts();
  Object? _current;

  @override
  void initState() {
    super.initState();
    _current = widget.jump.topOf({for (final p in _prompts) p.row});
    unawaited(_watch());
    unawaited(_checks.load().then((c) {
      if (mounted) setState(() => _checked = c);
    }));
    // 도구·승인의 나이는 받은 뒤 흐른 만큼 더해 그린다 — 데스크톱 카드와 같다.
    _tick = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted && _card?.facts != null) setState(() {});
    });
  }

  @override
  void dispose() {
    _gone = true;
    _tick?.cancel();
    _retry?.cancel();
    if (_wake?.isCompleted == false) _wake!.complete();
    super.dispose();
  }

  /// 시트가 열려 있는 동안 원본의 `/term/pane-info` 에 매달린다 — 바뀔 때만 답이 온다.
  Future<void> _watch() async {
    String? since;
    while (!_gone && !widget.server.isClosed) {
      try {
        final answer = await widget.server.paneInfo(widget.pane, since: since);
        if (_gone) return;
        if (answer.error != null) {
          since = null;
          setState(() => _issue = paneInfoIssue(answer.error!));
          if (answer.error == 'update_needed') return;
          await _sleep(const Duration(seconds: 3));
          continue;
        }
        since = answer.seq;
        setState(() {
          _card = answer.card;
          _cardAt = DateTime.now();
          _issue = null;
        });
      } on ServerException {
        if (_gone) return;
        since = null;
        setState(() => _issue = paneInfoIssue('unreachable'));
        await _sleep(const Duration(seconds: 5));
      }
    }
  }

  /// 다시 묻기 전 쉼 — 시트를 닫으면 바로 깨어 끝난다.
  Future<void> _sleep(Duration d) {
    final wake = _wake = Completer<void>();
    _retry = Timer(d, () {
      if (!wake.isCompleted) wake.complete();
    });
    return wake.future;
  }

  Future<void> _toggle(MyPrompt p) async {
    final next = await _checks.toggle(p.checkKey);
    if (mounted) setState(() => _checked = next);
  }

  Future<void> _go(MyPrompt p) async {
    final nav = Navigator.of(context);
    final messenger = ScaffoldMessenger.maybeOf(context);
    nav.pop();
    final ok = await widget.jump.toTop(p.row);
    if (!ok) {
      messenger?.showSnackBar(const SnackBar(content: Text('대화 보기에서 그 말을 찾지 못했어요')));
    }
  }

  void _terminal() {
    Navigator.of(context).pop();
    widget.onTerminal();
  }

  void _openLink(FocusLink link) {
    if (link.path != null) {
      unawaited(copyAndTell(context, link.path!, done: '경로를 복사했어요'));
    } else if (link.port != null) {
      final nav = Navigator.of(context);
      nav.pop();
      unawaited(openShownLink(nav, widget.server, Uri.parse('http://localhost:${link.port}/'), machine: widget.pane.machine));
    }
  }

  /// 0 은 지금, 1 은 내가 한 말.
  int _tab = 0;

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    final elapsed = _cardAt == null ? 0 : DateTime.now().difference(_cardAt!).inMilliseconds;
    final card = _card, pane = widget.pane;
    final said = [
      for (final (i, p) in _prompts.indexed)
        _PromptRow(
          prompt: p,
          last: i == _prompts.length - 1,
          checked: _checked.contains(p.checkKey),
          current: identical(p.row, _current),
          onTap: () => unawaited(_go(p)),
          onCheck: () => unawaited(_toggle(p)),
        ),
    ];
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: media.size.height * 0.88),
      child: ListView(
        shrinkWrap: true,
        padding: EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.pagePad + media.padding.bottom),
        children: [
          _InfoHead(server: widget.server, pane: pane, facts: card?.facts, onTerminal: _terminal),
          const SizedBox(height: 14),
          if (said.isNotEmpty) ...[
            ChoiceSegments<int>(
              key: const Key('pane-info-tabs'),
              segments: [
                const ButtonSegment(value: 0, label: Text('지금')),
                ButtonSegment(value: 1, label: Text('내가 한 말 ${said.length}')),
              ],
              showSelectedIcon: false,
              selected: _tab,
              onChanged: (t) => setState(() => _tab = t),
            ),
            const SizedBox(height: 14),
          ],
          if (_tab == 0) ...[
            _Facts(pane: pane, card: card, onLink: _openLink),
            const SizedBox(height: 14),
            _NowPlate(card: card, issue: _issue, elapsedMs: elapsed),
          ] else
            _InfoPlate(children: said),
        ],
      ),
    );
  }
}

class _InfoPlate extends StatelessWidget {
  const _InfoPlate({required this.children});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => PlateBox(
    decoration: TwinTone.of(context).plate(BorderRadius.circular(Look.settingRadius)),
    child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: children),
  );
}

/// 누구의 칸이고 지금 어떤가 — 얼굴, 하는 일, 상태. 오른쪽은 터미널로 가는 단추.
class _InfoHead extends StatelessWidget {
  const _InfoHead({required this.server, required this.pane, required this.facts, required this.onTerminal});
  final Server server;
  final Pane pane;
  final FocusFacts? facts;
  final VoidCallback onTerminal;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final mark = CellMark.of(pane, paneSignalOf(pane));
    return Row(
      children: [
        ClipOval(
          child: ColoredBox(
            color: scheme.onSurface.withValues(alpha: 0.08),
            child: StudentFace.of(pane, server: server, size: 52),
          ),
        ),
        const SizedBox(width: 13),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(pane.mapTitle, maxLines: 2, overflow: TextOverflow.ellipsis, style: theme.textTheme.titleMedium),
              const SizedBox(height: 3),
              Row(
                children: [
                  Text(pane.displayName, style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant)),
                  if (mark != null) ...[const SizedBox(width: 9), Flexible(child: mark)],
                ],
              ),
            ],
          ),
        ),
        const SizedBox(width: 8),
        Semantics(
          button: true,
          label: '터미널로 보기',
          child: PlateBox(
            decoration: TwinTone.of(context).plate(BorderRadius.circular(22)),
            child: InkWell(key: const Key('pane-info-terminal'), onTap: onTerminal, child: SizedBox.square(dimension: 44, child: Icon(Glyphs.terminal, size: 20))),
          ),
        ),
      ],
    );
  }
}

String _count(int n) => n >= 1000000
    ? '${(n / 1000000).toStringAsFixed(n % 1000000 == 0 ? 0 : 1)}M'
    : n >= 1000
    ? '${n ~/ 1000}k'
    : '$n';

/// 이 칸의 사실 — 문맥이 얼마나 찼나, 모델, 폴더, 떠 있는 서버. 폴더는 경로를 복사하고 서버는 연다.
class _Facts extends StatelessWidget {
  const _Facts({required this.pane, required this.card, required this.onLink});
  final Pane pane;
  final FocusCard? card;
  final ValueChanged<FocusLink> onLink;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final facts = card?.facts, percent = facts?.contextPercent;
    final cwd = card?.cwd ?? pane.cwd;
    Widget line(IconData icon, String name, String value, {VoidCallback? onTap, Widget? below}) => InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(14, 12, 12, 12),
        child: Column(
          children: [
            Row(
              children: [
                Icon(icon, size: 19, color: scheme.primary),
                const SizedBox(width: 12),
                Text(name, style: theme.textTheme.bodyMedium),
                const SizedBox(width: 12),
                Expanded(
                  child: Text(value, textAlign: TextAlign.right, maxLines: 1, overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodyMedium?.copyWith(color: scheme.onSurfaceVariant)),
                ),
                if (onTap != null) ...[const SizedBox(width: 5), Icon(Glyphs.chevron_right, size: 15, color: scheme.outline)],
              ],
            ),
            ?below,
          ],
        ),
      ),
    );
    final lines = [
      if (percent != null)
        line(
          Glyphs.description_outlined,
          '문맥',
          '${percent.toStringAsFixed(0)}% · ${_count(facts!.contextTokens ?? 0)} / ${_count(facts.contextWindow ?? 0)}',
          below: Padding(
            padding: const EdgeInsets.only(top: 9, left: 31),
            child: LinearProgressIndicator(
              value: percent / 100,
              minHeight: 5,
              borderRadius: BorderRadius.circular(3),
              color: percent >= 80 ? StatusStyle.attention : scheme.primary,
              backgroundColor: scheme.onSurface.withValues(alpha: 0.12),
            ),
          ),
        ),
      line(Glyphs.build_outlined, '모델', [pane.modelLabel ?? card?.model ?? '', pane.effortLabel ?? card?.effort ?? ''].where((s) => s.isNotEmpty).join(' · ')),
      if (cwd.isNotEmpty) line(Glyphs.tab_docs, '폴더', tildePath(cwd), onTap: () => onLink(FocusLink('경로', cwd, path: cwd))),
      for (final p in card?.ports ?? const <FocusPort>[])
        line(Glyphs.public, '서버', ':${p.port} ${p.site}', onTap: () => onLink(FocusLink('포트', '${p.port}', port: p.port))),
    ];
    return _InfoPlate(children: [
      for (final (i, l) in lines.indexed) ...[if (i > 0) Divider(indent: 45, height: 1, color: scheme.outline.withValues(alpha: 0.6)), l],
    ]);
  }
}

/// 지금 도는 것부터 방금 끝난 것까지 — 도구마다 한 줄. 도는 것은 시간이 흐르고, 끝난 것은 걸린 시간만 남는다.
class _NowPlate extends StatelessWidget {
  const _NowPlate({required this.card, required this.issue, required this.elapsedMs});
  final FocusCard? card;
  final String? issue;
  final int elapsedMs;

  static String _took(int ms) => ms < 1000 ? '${(ms / 1000).toStringAsFixed(1)}초' : focusSeconds(ms ~/ 1000);

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final facts = card?.facts;
    Widget row(IconData icon, String name, String label, String time, {Color? tone, bool dim = false}) => Padding(
      padding: const EdgeInsets.fromLTRB(14, 10, 14, 10),
      child: Row(
        children: [
          Icon(icon, size: 17, color: tone ?? scheme.onSurfaceVariant),
          const SizedBox(width: 11),
          Expanded(
            child: Text.rich(
              TextSpan(children: [
                TextSpan(text: name, style: TextStyle(fontWeight: FontWeight.w600, color: dim ? scheme.onSurfaceVariant : scheme.onSurface)),
                if (label.isNotEmpty) TextSpan(text: '  $label', style: TextStyle(color: scheme.onSurfaceVariant)),
              ]),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall,
            ),
          ),
          const SizedBox(width: 10),
          Text(time, style: theme.textTheme.labelSmall?.copyWith(color: tone ?? scheme.onSurfaceVariant)),
        ],
      ),
    );
    String age(int ms) => focusSeconds((ms + elapsedMs) ~/ 1000);
    final busy = StatusStyle.successText(scheme);
    final rows = [
      if (facts?.askTool != null)
        row(Glyphs.error_outline, '승인', '${facts!.askTool} ${facts.askPreview}', age(facts.askAgeMs), tone: StatusStyle.attention),
      for (final t in facts?.tools ?? const <FocusTool>[]) row(toolIcon(t.tool), t.tool, t.label, age(t.ageMs), tone: busy),
      for (final t in facts?.background ?? const <FocusTask>[])
        row(Glyphs.checklist, '뒤에서', t.label.isEmpty ? t.kind : t.label, age(t.ageMs), tone: scheme.primary),
      for (final t in (facts?.recent ?? const <FocusTool>[]).take(3))
        row(toolIcon(t.tool), t.tool, t.label, _took(t.tookMs ?? 0), dim: true, tone: t.error ? scheme.error : null),
    ];
    final note = issue ??
        (card == null
            ? '읽는 중이에요'
            : facts == null
            ? '이 칸은 지금 하는 일을 알려 오지 않아요'
            : rows.isEmpty
            ? '지금은 쉬고 있어요'
            : null);
    if (note != null) {
      rows.insert(0, Padding(
        padding: const EdgeInsets.all(14),
        child: Text(note, style: theme.textTheme.bodySmall?.copyWith(
          color: issue == null ? scheme.onSurfaceVariant : machineInk(StatusStyle.attention, scheme.surface))),
      ));
    }
    return _InfoPlate(children: rows);
  }
}

/// 내가 한 말 한 줄 — 누르면 대화의 그 자리로 간다. 왼쪽 동그라미는 끝낸 것 표시, 지금 대화가 서 있는 말은 강조색이다.
class _PromptRow extends StatelessWidget {
  const _PromptRow({
    required this.prompt,
    required this.last,
    required this.checked,
    required this.current,
    required this.onTap,
    required this.onCheck,
  });
  final MyPrompt prompt;
  final bool last, checked, current;
  final VoidCallback onTap;
  final VoidCallback onCheck;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final dim = scheme.onSurfaceVariant;
    return InkWell(
      onTap: onTap,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: current ? scheme.primary.withValues(alpha: 0.12) : null,
          border: last ? null : Border(bottom: BorderSide(color: scheme.outline.withValues(alpha: 0.5))),
        ),
        child: Row(
          children: [
            Semantics(
              checked: checked,
              label: checked ? '체크 풀기' : '끝낸 것으로 체크',
              child: InkResponse(
                onTap: onCheck,
                radius: 20,
                child: SizedBox(
                  width: 46,
                  height: 50,
                  child: Icon(
                    checked ? Icons.check_circle_rounded : Icons.radio_button_unchecked_rounded,
                    size: 20,
                    color: checked ? StatusStyle.successText(scheme) : scheme.outline,
                  ),
                ),
              ),
            ),
            Expanded(
              child: Text(
                prompt.text.trim().split('\n').first,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: current ? scheme.primary : (checked ? dim : scheme.onSurface),
                  fontWeight: current ? FontWeight.w600 : null,
                ),
              ),
            ),
            if (prompt.at case final at?) ...[
              const SizedBox(width: 10),
              Text(_when(at), style: theme.textTheme.labelSmall?.copyWith(color: dim, fontWeight: FontWeight.w400)),
            ],
            const SizedBox(width: 14),
          ],
        ),
      ),
    );
  }

  /// 오늘 한 말은 시각만.
  static String _when(DateTime at) {
    final now = DateTime.now(), full = promptClock(at);
    return at.year == now.year && at.month == now.month && at.day == now.day ? full.split(' ').last : full;
  }
}
