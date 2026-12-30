import 'dart:async';

import 'package:flutter/material.dart';

import '../approvals.dart';
import '../look.dart';
import '../relay_account.dart';
import '../status_style.dart';
import '../twins_loading.dart';
import '../glyphs.dart';

/// 원격 승인 한 건 — 어느 기기·어느 학생·도구, 입력 원문 전부, [거절]·[허락]. 요청마다 한 번이고
/// 「항상 허락」은 없다(docs/remote-approval.md). 다른 곳에서 닫히면 이 화면이 그 사실을 말하고 단추를 거둔다.
class ApprovalScreen extends StatefulWidget {
  const ApprovalScreen({super.key, required this.center, required this.id});

  final ApprovalCenter center;
  final String id;

  @override
  State<ApprovalScreen> createState() => _ApprovalScreenState();
}

class _ApprovalScreenState extends State<ApprovalScreen> {
  Timer? _tick;
  bool _busy = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    widget.center.addListener(_changed);
    _tick = Timer.periodic(const Duration(seconds: 1), (_) => _changed());
    if (widget.center.byId(widget.id) == null) unawaited(widget.center.refresh());
  }

  @override
  void dispose() {
    _tick?.cancel();
    widget.center.removeListener(_changed);
    super.dispose();
  }

  void _changed() {
    if (mounted) setState(() {});
  }

  Future<void> _decide(Approval a, bool allow) async {
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await widget.center.decide(a, allow);
    } on AccountException catch (e) {
      _error = e.message;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final a = widget.center.byId(widget.id);
    return TwinBackdrop(
      child: Scaffold(
        backgroundColor: Colors.transparent,
        appBar: AppBar(
          backgroundColor: Colors.transparent,
          title: const Text('승인 요청'),
          leading: IconButton(
            tooltip: '닫기',
            icon: Icon(Glyphs.close_rounded),
            onPressed: () => Navigator.of(context).maybePop(),
          ),
        ),
        body: a == null
            ? const Center(child: TwinsLoading())
            : _Body(
                approval: a,
                remainingMs: widget.center.remainingMs(a),
                busy: _busy,
                error: _error,
                onDecide: (allow) => unawaited(_decide(a, allow)),
              ),
      ),
    );
  }
}

class _Body extends StatelessWidget {
  const _Body({
    required this.approval,
    required this.remainingMs,
    required this.busy,
    required this.error,
    required this.onDecide,
  });

  final Approval approval;
  final int remainingMs;
  final bool busy;
  final String? error;
  final void Function(bool allow) onDecide;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final a = approval;
    final dim = theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant, fontSize: Look.sub);
    final mono = TextStyle(
      fontFamily: 'TermMono',
      fontFamilyFallback: Look.flowMonoFallback,
      fontSize: 14,
      height: 1.45,
      color: scheme.onSurface,
    );
    final open = a.pending && remainingMs > 0;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Expanded(
          child: ListView(
            key: const Key('approval-body'),
            padding: const EdgeInsets.fromLTRB(Look.pagePad, 4, Look.pagePad, Look.groupGap),
            children: [
              DecoratedBox(
                decoration: TwinTone.of(context).cardBox(),
                child: Padding(
                  padding: const EdgeInsets.all(Look.cardPad),
                  child: Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              a.student.isEmpty ? '캐릭터' : a.student,
                              key: const Key('approval-student'),
                              style: theme.textTheme.titleMedium?.copyWith(
                                fontSize: Look.title,
                                fontWeight: FontWeight.w600,
                              ),
                            ),
                            const SizedBox(height: Look.rowGap),
                            Text(
                              [a.machine, if (a.pane.isNotEmpty) a.pane].join(' · '),
                              key: const Key('approval-machine'),
                              style: dim,
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(width: 12),
                      _Chip(
                        text: a.tool,
                        color: scheme.primary,
                      ),
                    ],
                  ),
                ),
              ),
              if (a.cwd.isNotEmpty) ...[
                const SizedBox(height: Look.groupGap),
                Text('폴더', style: dim?.copyWith(fontWeight: FontWeight.w600)),
                const SizedBox(height: Look.groupTitleGap),
                SelectableText(a.cwd, style: mono.copyWith(color: scheme.onSurfaceVariant)),
              ],
              for (final f in a.fields) ...[
                const SizedBox(height: Look.groupGap),
                Text(f.label, style: dim?.copyWith(fontWeight: FontWeight.w600)),
                const SizedBox(height: Look.groupTitleGap),
                Container(
                  key: Key('approval-field-${f.name}'),
                  padding: const EdgeInsets.all(12),
                  decoration: TwinTone.of(context).plate(Look.corners),
                  child: SelectableText(f.text.isEmpty ? '(빈 글)' : f.text, style: mono),
                ),
              ],
              if (a.truncated) ...[
                const SizedBox(height: Look.groupGap),
                ApprovalBand(
                  key: const Key('approval-truncated'),
                  text: '원문이 길어 앞부분만 실렸어요. 허락은 원래 창에서만 할 수 있어요.',
                  color: scheme.error,
                ),
              ],
            ],
          ),
        ),
        SafeArea(
          top: false,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(Look.pagePad, 8, Look.pagePad, Look.pagePad),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                if (error case final e?) ...[
                  Semantics(
                    liveRegion: true,
                    child: Text(e, key: const Key('approval-error'), style: TextStyle(color: scheme.error)),
                  ),
                  const SizedBox(height: 8),
                ],
                if (open) ...[
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          _left(remainingMs),
                          key: const Key('approval-left'),
                          style: dim,
                        ),
                      ),
                      Text('이 요청 한 번만', style: dim),
                    ],
                  ),
                  const SizedBox(height: 8),
                  Row(
                    children: [
                      Expanded(
                        child: ApprovalButton(
                          key: const Key('approval-deny'),
                          label: '거절',
                          fill: scheme.error.withValues(alpha: Look.dangerTint),
                          ink: scheme.error,
                          onPressed: busy ? null : () => onDecide(false),
                        ),
                      ),
                      const SizedBox(width: Look.cardGap),
                      Expanded(
                        child: ApprovalButton(
                          key: const Key('approval-allow'),
                          label: '허락',
                          fill: scheme.primary,
                          ink: scheme.onPrimary,
                          busy: busy,
                          onPressed: busy || a.truncated ? null : () => onDecide(true),
                        ),
                      ),
                    ],
                  ),
                ] else
                  ApprovalBand(
                    key: const Key('approval-closed'),
                    text: a.pending ? '2분이 지나 원래 창으로 돌아갔어요' : a.closedLine,
                    color: a.state == 'allowed'
                        ? StatusStyle.successInk
                        : a.state == 'denied'
                        ? scheme.error
                        : scheme.onSurfaceVariant,
                  ),
              ],
            ),
          ),
        ),
      ],
    );
  }
}

String _left(int ms) {
  final s = (ms / 1000).ceil().clamp(0, 9999);
  return '${s ~/ 60}:${(s % 60).toString().padLeft(2, '0')} 남음 · 지나면 원래 창으로';
}

class _Chip extends StatelessWidget {
  const _Chip({required this.text, required this.color});
  final String text;
  final Color color;

  @override
  Widget build(BuildContext context) => Container(
    height: Look.chipH,
    padding: const EdgeInsets.symmetric(horizontal: Look.chipPadX),
    alignment: Alignment.center,
    decoration: BoxDecoration(color: color.withValues(alpha: 0.16), borderRadius: BorderRadius.circular(Look.chipH)),
    child: Text(
      text,
      style: TextStyle(fontSize: Look.chip, fontWeight: FontWeight.w600, color: color),
    ),
  );
}

/// 승인 화면·대화 안 카드의 알림 띠 — 그 색 12% 바탕에 그 색 글자.
class ApprovalBand extends StatelessWidget {
  const ApprovalBand({super.key, required this.text, required this.color});
  final String text;
  final Color color;

  @override
  Widget build(BuildContext context) => Container(
    constraints: const BoxConstraints(minHeight: Look.tap),
    padding: const EdgeInsets.symmetric(horizontal: Look.cardPad, vertical: 10),
    alignment: Alignment.centerLeft,
    decoration: BoxDecoration(color: color.withValues(alpha: Look.dangerTint), borderRadius: Look.corners),
    child: Text(text, style: TextStyle(color: color, fontSize: Look.body)),
  );
}

/// 승인 화면·대화 안 카드의 단추 — 높이 44, 모서리 12, 테 없음. [busy] 면 도는 표시.
class ApprovalButton extends StatelessWidget {
  const ApprovalButton({
    super.key,
    required this.label,
    required this.fill,
    required this.ink,
    required this.onPressed,
    this.busy = false,
  });

  final String label;
  final Color fill;
  final Color ink;
  final VoidCallback? onPressed;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final off = onPressed == null;
    return SizedBox(
      height: Look.buttonH,
      child: Material(
        color: off ? fill.withValues(alpha: fill.a * 0.4) : fill,
        borderRadius: Look.corners,
        child: InkWell(
          borderRadius: Look.corners,
          onTap: onPressed,
          child: Center(
            child: busy
                ? SizedBox.square(dimension: 18, child: CircularProgressIndicator.adaptive(strokeWidth: 2, valueColor: AlwaysStoppedAnimation(ink)))
                : Text(
                    label,
                    style: TextStyle(
                      fontSize: Look.body,
                      fontWeight: FontWeight.w600,
                      color: off ? ink.withValues(alpha: 0.5) : ink,
                    ),
                  ),
          ),
        ),
      ),
    );
  }
}

/// 앱이 앞에 있을 때 새 요청을 알리는 위쪽 띠. 누르면 [ApprovalScreen], 그 요청이 닫히면 저절로 걷힌다.
class ApprovalBanner extends StatelessWidget {
  const ApprovalBanner({super.key, required this.center, required this.id, required this.onOpen, required this.onDismiss});

  final ApprovalCenter center;
  final String id;
  final VoidCallback onOpen;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    return ListenableBuilder(
      listenable: center,
      builder: (context, _) {
        final a = center.byId(id);
        if (a == null || !a.pending) {
          WidgetsBinding.instance.addPostFrameCallback((_) => onDismiss());
          return const SizedBox.shrink();
        }
        return TopBanner(
          key: const Key('approval-banner'),
          title: '${a.student.isEmpty ? '캐릭터' : a.student} · 승인 요청',
          detail: '${a.machine} · ${a.tool} · ${a.headline}',
          onOpen: onOpen,
          onDismiss: onDismiss,
        );
      },
    );
  }
}

/// 앱을 보는 동안 사람의 답을 기다리는 일 하나 — 위쪽 띠. 누르면 열고 X 는 나중에.
class TopBanner extends StatelessWidget {
  const TopBanner({super.key, required this.title, required this.detail, required this.onOpen, required this.onDismiss});

  final String title;
  final String detail;
  final VoidCallback onOpen;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return SafeArea(
      bottom: false,
      child: Padding(
        padding: const EdgeInsets.fromLTRB(Look.pagePad, 8, Look.pagePad, 0),
        child: DecoratedBox(
          decoration: TwinTone.of(context).cardBox(),
          child: Material(
            type: MaterialType.transparency,
            child: InkWell(
              borderRadius: Look.cardCorners,
              onTap: onOpen,
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: Look.row2),
                child: Row(
                  children: [
                    const SizedBox(width: Look.stripeX),
                    Container(
                      width: Look.stripe,
                      height: Look.stripeH,
                      decoration: BoxDecoration(
                        color: StatusStyle.attention,
                        borderRadius: BorderRadius.circular(Look.stripe),
                      ),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            title,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: const TextStyle(fontSize: Look.body, fontWeight: FontWeight.w600),
                          ),
                          const SizedBox(height: Look.rowGap),
                          Text(
                            detail,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(fontSize: Look.sub, color: scheme.onSurfaceVariant),
                          ),
                        ],
                      ),
                    ),
                    IconButton(
                      tooltip: '나중에',
                      icon: Icon(Glyphs.close_rounded, size: Look.iconSize),
                      onPressed: onDismiss,
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
