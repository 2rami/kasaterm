import 'package:flutter/material.dart';

import '../hub_activity.dart';
import '../hub_model.dart';
import '../look.dart';
import '../machine_look.dart';
import '../server.dart';
import '../status_style.dart';
import '../student_art.dart';
import '../student_walk.dart';
import '../twins_loading.dart';
import '../glyphs.dart';

/// 허브의 활동 보기 — 지도 대신 「누가 내 답을 기다리나」 묶음 목록(design.md 「허브 활동 보기」).
/// 묶음 하나 = 둥근 판 하나, 줄은 허브 학생 줄과 같은 얼굴·이름·시간 자리에 방·기기와 미리보기 칸을 더한다.
class ActivityBoard extends StatelessWidget {
  const ActivityBoard({
    super.key,
    required this.server,
    required this.groups,
    required this.deviceName,
    required this.onOpen,
    required this.onBack,
    this.spots = const {},
  });

  final Server server;
  final List<ActivityGroup> groups;
  final String Function(HubSection) deviceName;
  final void Function(Pane) onOpen;

  /// 빈 화면의 다음 행동 — 지도로 돌아간다.
  final VoidCallback onBack;

  /// 위쪽 상태 알약을 누르면 그 묶음까지 굴리는 자리.
  final Map<ActivityState, GlobalKey> spots;

  @override
  Widget build(BuildContext context) {
    if (groups.isEmpty) {
      return TwinsNotice(
        key: const Key('activity-empty'),
        text: '답을 기다리거나 일하는 캐릭터가 없어요',
        action: FilledButton.tonalIcon(
          onPressed: onBack,
          icon: Icon(Glyphs.map_outlined, size: Look.iconSize),
          label: const Text('지도로 돌아가기'),
        ),
      );
    }
    final theme = Theme.of(context);
    final head = theme.textTheme.bodySmall?.copyWith(
      fontSize: Look.sub,
      fontWeight: FontWeight.w600,
      color: theme.colorScheme.onSurfaceVariant,
    );
    return Column(
      key: const Key('activity-board'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (i, g) in groups.indexed) ...[
          Padding(
            key: spots[g.state],
            // 첫 묶음 위엔 상태 알약이 제 여백을 이미 뒀다.
            padding: EdgeInsets.fromLTRB(4, i == 0 ? 0 : Look.groupGap, 4, Look.groupTitleGap),
            child: Row(
              children: [
                Flexible(child: Text(g.state.label, style: head, overflow: TextOverflow.ellipsis)),
                const SizedBox(width: 6),
                Text('${g.rows.length}', style: head),
              ],
            ),
          ),
          Container(
            key: ValueKey('activity-${g.state.name}'),
            decoration: TwinTone.of(context).cardBox(),
            child: ClipRRect(
              borderRadius: Look.cardCorners,
              child: Material(
                type: MaterialType.transparency,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    for (final (i, row) in g.rows.indexed)
                      _ActivityTile(
                        key: ValueKey('activity-${row.pane.viewKey}'),
                        server: server,
                        row: row,
                        device: deviceName(row.section),
                        first: i == 0,
                        onTap: () => onOpen(row.pane),
                      ),
                  ],
                ),
              ),
            ),
          ),
        ],
      ],
    );
  }
}

class _ActivityTile extends StatelessWidget {
  const _ActivityTile({
    super.key,
    required this.server,
    required this.row,
    required this.device,
    required this.first,
    required this.onTap,
  });

  final Server server;
  final ActivityRow row;
  final String device;
  final bool first;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final pane = row.pane;
    final waiting = row.state == ActivityState.waiting;
    final time = elapsedLabel(row.secs);
    final place = [?row.room, device].where((s) => s.isNotEmpty).join(' · ');
    final (word, tone) = switch (row.state) {
      ActivityState.waiting => (pane.statusWord, machineInk(StatusStyle.attention, scheme.surface)),
      ActivityState.stalled => ('오류', scheme.error),
      ActivityState.working => ('작업', scheme.primary),
      ActivityState.unseen when row.blocked => ('막힘', machineInk(StatusStyle.attention, scheme.surface)),
      ActivityState.unseen => ('완료', StatusStyle.successText(scheme)),
    };
    final icon = switch (row.state) {
      ActivityState.waiting => pane.kind == 'permission' ? Glyphs.lock_open_outlined : Glyphs.help_outline,
      ActivityState.stalled => Glyphs.warning_amber_rounded,
      ActivityState.working => Glyphs.history,
      ActivityState.unseen => row.blocked ? Glyphs.block : Glyphs.check_circle_outline,
    };
    final face = StudentFace.of(pane, server: server, size: Look.face);
    final body = Container(
      constraints: const BoxConstraints(minHeight: Look.row2),
      padding: const EdgeInsets.fromLTRB(Look.cardPad, 10, Look.cardPad, 10),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 2),
            child: walkingFace(face,
                working: row.state == ActivityState.working, server: server, pane: pane, size: Look.face),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Row(
                  children: [
                    // 이름이 남는 폭을 다 쓴다 — Flexible 과 Spacer 를 나란히 두면 반씩 나눠 이름이 반 폭에서 잘렸다.
                    Expanded(
                      child: Row(
                        children: [
                          Flexible(
                            child: Text(
                              pane.rowTitle,
                              style: theme.textTheme.titleSmall,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                          if ((pane.mirrorOf ?? '').isNotEmpty) ...[
                            const SizedBox(width: 6),
                            MirrorTag(pane.mirrorOf!),
                          ],
                        ],
                      ),
                    ),
                    if (time != null) ...[
                      const SizedBox(width: 6),
                      Text(time, style: elapsedStyle(row.secs!, theme)),
                    ],
                  ],
                ),
                const SizedBox(height: Look.rowGap),
                SizedBox(
                  height: Look.subLine,
                  child: Text(
                    place,
                    style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ),
                const SizedBox(height: 8),
                _Preview(icon: icon, word: word, tone: tone, text: row.preview),
              ],
            ),
          ),
        ],
      ),
    );
    return InkWell(
      onTap: onTap,
      child: CustomPaint(
        painter: first ? null : InsetLine(scheme.outline, Look.cardPad + Look.face + 12),
        child: Stack(
          children: [
            if (waiting)
              Positioned(
                left: Look.stripeX,
                top: 0,
                bottom: 0,
                child: Center(
                  child: Container(
                    width: Look.stripe,
                    height: Look.stripeH,
                    decoration: BoxDecoration(
                      color: StatusStyle.attention,
                      borderRadius: BorderRadius.circular(Look.stripe),
                    ),
                  ),
                ),
              ),
            body,
          ],
        ),
      ),
    );
  }
}

/// 물음·사정·보고 한 줄 칸 — 대화 보기의 도구 묶음과 같은 톤 채움(`surface_hover` 60%) 모서리 12.
class _Preview extends StatelessWidget {
  const _Preview({required this.icon, required this.word, required this.tone, this.text});

  final IconData icon;
  final String word;
  final Color tone;
  final String? text;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: scheme.surfaceContainerHighest.withValues(alpha: 0.6),
        borderRadius: Look.corners,
      ),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Padding(
            padding: const EdgeInsets.only(top: 1),
            child: Icon(icon, size: Look.previewIcon, color: tone),
          ),
          const SizedBox(width: 6),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  word,
                  style: theme.textTheme.bodySmall?.copyWith(color: tone, fontWeight: FontWeight.w600),
                ),
                if (text != null)
                  Text(
                    text!,
                    style: theme.textTheme.bodySmall?.copyWith(color: scheme.onSurface),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// 위쪽 1px 선을 [inset] 부터 오른쪽 끝까지 — 판 안의 안쪽 선(design.md 「행」). 허브 학생 줄도 쓴다.
class InsetLine extends CustomPainter {
  const InsetLine(this.color, this.inset);

  final Color color;
  final double inset;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawRect(Rect.fromLTWH(inset, 0, size.width - inset, 1), Paint()..color = color);
  }

  @override
  bool shouldRepaint(InsetLine old) => old.color != color || old.inset != inset;
}
