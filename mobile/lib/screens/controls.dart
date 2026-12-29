import 'dart:async';

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../claude_style.dart' show claudeBrand;
import '../contrast.dart';
import '../key_bar_prefs.dart';
import '../look.dart';
import '../plate.dart';
import '../shell_blocks.dart' show tildePath;
import '../twins_loading.dart';
import 'settings_glyph.dart';
import '../apple_look.dart';
import '../glyphs.dart';

/// 입력칸 오른쪽 보내기 44×44 — 글이 있으면 강조 채움·화살표, 없으면 톤 채움·흐린 화살표.
/// 대화(`round`)는 A 이전 모습이라 늘 강조색으로 채운 원이다.
class SendButton extends StatelessWidget {
  const SendButton({
    super.key,
    required this.ready,
    required this.onPressed,
    this.busy = false,
    this.icon,
    this.round = false,
    this.size = Look.tap,
  });

  /// 단추 지름 — iOS 입력 카드 안은 Rex 처럼 작은 원이다(`Look.appleSend`).
  final double size;
  final bool ready;
  final bool busy;
  final VoidCallback? onPressed;
  final IconData? icon;
  final bool round;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final on = ready && !busy && onPressed != null;
    return SizedBox.square(
      dimension: size,
      child: IconButton(
        tooltip: '보내기',
        padding: size < Look.tap ? EdgeInsets.zero : null,
        iconSize: size < Look.tap ? 18 : null,
        onPressed: busy ? null : onPressed,
        style: round
            ? IconButton.styleFrom(
                shape: const CircleBorder(),
                backgroundColor: scheme.primary,
                foregroundColor: scheme.onPrimary,
                disabledBackgroundColor: scheme.primary.withValues(alpha: 0.4),
                disabledForegroundColor: scheme.onPrimary,
              )
            : IconButton.styleFrom(
                shape: RoundedRectangleBorder(borderRadius: Look.corners),
                backgroundColor: on ? scheme.primary : scheme.surfaceContainerHigh,
                foregroundColor: on ? scheme.onPrimary : scheme.onSurfaceVariant,
                disabledBackgroundColor: scheme.surfaceContainerHigh,
              ),
        icon: busy
            ? SizedBox(
                width: 18,
                height: 18,
                child: CircularProgressIndicator.adaptive(
                  strokeWidth: 2,
                  valueColor: round ? AlwaysStoppedAnimation(scheme.onPrimary) : null,
                ),
              )
            : Icon(icon ?? Glyphs.arrow_upward_rounded),
      ),
    );
  }
}

/// 대화 말풍선 — 내 말은 강조색, 상대 말은 다른 판과 같은 색으로 채우고 말한 쪽 아래 모서리를 꼬리로 좁힌다.
class SpeechBubble extends StatelessWidget {
  const SpeechBubble({
    super.key,
    required this.mine,
    required this.child,
    this.fill,
    this.maxWidth,
  });

  final bool mine;
  final Widget child;

  /// 기본 채움 대신 — 예약처럼 아직 안 간 내 말.
  final Color? fill;
  final double? maxWidth;

  /// 말풍선 안 글자색.
  static Color ink(BuildContext context, {required bool mine}) {
    final scheme = Theme.of(context).colorScheme;
    return mine ? scheme.onPrimary : scheme.onSurface;
  }

  @override
  Widget build(BuildContext context) {
    const r = Radius.circular(Look.bubbleRadius);
    const tail = Radius.circular(Look.bubbleTail);
    return Container(
      constraints: maxWidth == null
          ? null
          : BoxConstraints(maxWidth: maxWidth!),
      padding: const EdgeInsets.symmetric(
        horizontal: Look.bubblePadX,
        vertical: Look.bubblePadY,
      ),
      decoration: TwinTone.of(context).plate(
        BorderRadius.only(
          topLeft: r,
          topRight: r,
          bottomLeft: mine ? r : tail,
          bottomRight: mine ? tail : r,
        ),
        color: fill ?? (mine ? Theme.of(context).colorScheme.primary : null),
      ),
      child: child,
    );
  }
}

/// 대화상자·시트 안 — 주 동작은 강조색으로 채운 단추(모서리 8). 모달은 A 이전 모습이라 테만 있는 전역 단추를 여기서 덮는다.
class ModalLook extends StatelessWidget {
  const ModalLook({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final dialog = child;
    if (dialog is AlertDialog && isApple(context)) return _appleAlert(dialog, scheme.error);
    return Theme(
      data: theme.copyWith(
        filledButtonTheme: FilledButtonThemeData(
          style: FilledButton.styleFrom(
            backgroundColor: scheme.primary,
            foregroundColor: scheme.onPrimary,
            minimumSize: const Size(Look.tap, Look.buttonH),
            padding: const EdgeInsets.symmetric(horizontal: Look.buttonPadX),
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(Look.modalButtonRadius),
            ),
            textStyle: theme.textTheme.labelLarge,
            elevation: 0,
          ),
        ),
      ),
      child: child,
    );
  }
}

/// 아이폰의 확인 창은 iOS 경고 창이다. 화면마다 두 모양을 따로 짓지 않게, 이미 지은 AlertDialog 의 제목·내용·단추를
/// 옮겨 담는다 — 채운 단추는 굵은 기본 동작, 위험색 단추는 빨간 글자가 된다.
Widget _appleAlert(AlertDialog d, Color danger) {
  bool risky(ButtonStyle? s) =>
      s?.backgroundColor?.resolve(const {}) == danger || s?.foregroundColor?.resolve(const {}) == danger;
  return CupertinoAlertDialog(
    title: d.title,
    // 내용 안의 입력칸·스위치 줄은 Material 부품이라 바탕 없는 Material 로 감싼다.
    content: d.content == null ? null : Material(type: MaterialType.transparency, child: d.content),
    actions: [
      for (final a in d.actions ?? const <Widget>[])
        if (a is ButtonStyleButton)
          CupertinoDialogAction(
            isDefaultAction: a is FilledButton,
            isDestructiveAction: risky(a.style),
            onPressed: a.onPressed,
            child: a.child ?? const SizedBox.shrink(),
          )
        else
          a,
    ],
  );
}

/// 입력칸 위에 이름표 — 떠 있는 이름표는 옆 칸 테에 걸린다(개발 서버 창에서 「경로」가 포트 칸에 걸렸다).
class LabeledField extends StatelessWidget {
  const LabeledField({super.key, required this.label, required this.child});

  final String label;
  final Widget child;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    mainAxisSize: MainAxisSize.min,
    children: [
      Text(
        label,
        style: Theme.of(context).textTheme.labelMedium?.copyWith(
          color: Theme.of(context).colorScheme.onSurfaceVariant,
        ),
      ),
      const SizedBox(height: 6),
      child,
    ],
  );
}

class SettingsOverview extends StatelessWidget {
  const SettingsOverview({
    super.key,
    required this.art,
    required this.title,
    this.detail,
    this.centered = false,
  });

  final Widget art;
  final String title;
  final String? detail;
  final bool centered;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final apple = isApple(context);
    final colors = theme.colorScheme;
    final summary = Column(
      crossAxisAlignment: centered ? CrossAxisAlignment.center : CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        Text(title, style: theme.textTheme.titleMedium, textAlign: centered ? TextAlign.center : null),
        if (detail case final text?) ...[
          const SizedBox(height: 4),
          Text(
            text,
            style: theme.textTheme.bodySmall?.copyWith(color: colors.onSurfaceVariant),
            textAlign: centered ? TextAlign.center : null,
          ),
        ],
      ],
    );
    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Color.alphaBlend(colors.primary.withValues(alpha: 0.08), colors.surface),
        borderRadius: apple ? BorderRadius.circular(Look.settingRadius) : Look.cardCorners,
        border: apple ? null : Border.all(color: colors.outlineVariant),
      ),
      child: centered
          ? Column(children: [art, const SizedBox(height: 12), summary])
          : Row(children: [art, const SizedBox(width: 14), Expanded(child: summary)]),
    );
  }
}

ThemeData settingsControlsTheme(ThemeData theme) {
  const shape = WidgetStatePropertyAll(StadiumBorder());
  final input = theme.inputDecorationTheme;
  final scheme = theme.colorScheme;
  OutlineInputBorder roundedInput(InputBorder? border, BorderSide fallback) =>
      OutlineInputBorder(
        borderRadius: BorderRadius.circular(999),
        borderSide: border?.borderSide ?? fallback,
      );

  ButtonStyle painted(ButtonStyle? style, {bool primary = false}) {
    ({Color fill, Color line, Color ink}) palette(Set<WidgetState> states) => settingsButtonColors(
      scheme,
      primary: primary,
      enabled: !states.contains(WidgetState.disabled),
      hovered: states.contains(WidgetState.hovered) || states.contains(WidgetState.focused),
    );
    return (style ?? const ButtonStyle()).copyWith(
      shape: shape,
      backgroundColor: WidgetStateProperty.resolveWith((states) => palette(states).fill),
      foregroundColor: WidgetStateProperty.resolveWith((states) => palette(states).ink),
      side: WidgetStateProperty.resolveWith((states) => BorderSide(color: palette(states).line)),
    );
  }

  return theme.copyWith(
    filledButtonTheme: FilledButtonThemeData(
      style: painted(theme.filledButtonTheme.style, primary: true),
    ),
    outlinedButtonTheme: OutlinedButtonThemeData(style: painted(theme.outlinedButtonTheme.style)),
    elevatedButtonTheme: ElevatedButtonThemeData(style: painted(theme.elevatedButtonTheme.style)),
    textButtonTheme: TextButtonThemeData(
      style: (theme.textButtonTheme.style ?? const ButtonStyle()).copyWith(
        shape: shape,
        foregroundColor: WidgetStateProperty.resolveWith((states) {
          if (states.contains(WidgetState.disabled)) {
            return scheme.onSurfaceVariant.withValues(alpha: 0.66);
          }
          final ink = Color.lerp(scheme.onSurface, scheme.primary, 0.38)!;
          return enforceContrast(ink, scheme.surface, 4.5);
        }),
      ),
    ),
    iconButtonTheme: IconButtonThemeData(
      style: (theme.iconButtonTheme.style ?? const ButtonStyle()).copyWith(shape: shape),
    ),
    inputDecorationTheme: input.copyWith(
      border: roundedInput(input.border, BorderSide.none),
      enabledBorder: roundedInput(input.enabledBorder, BorderSide.none),
      disabledBorder: roundedInput(input.disabledBorder, BorderSide.none),
      focusedBorder: roundedInput(input.focusedBorder, BorderSide(color: scheme.primary, width: 1.5)),
      errorBorder: roundedInput(input.errorBorder, BorderSide(color: scheme.error)),
      focusedErrorBorder: roundedInput(input.focusedErrorBorder, BorderSide(color: scheme.error, width: 1.5)),
    ),
  );
}

/// 설정 판의 바탕 — 아이폰은 iOS 묶음 목록처럼 테와 그림자 없이 둥근 면만, 안드로이드는 쌍둥이 카드.
Decoration settingsCard(BuildContext context) {
  final tone = TwinTone.of(context);
  return isApple(context)
      ? tone.plate(BorderRadius.circular(Look.settingRadius))
      : tone.cardBox();
}

double settingsPad(BuildContext context) => isApple(context) ? Look.settingPad : Look.cardPad;

/// 설정 줄의 이름 — 아이폰은 iOS 본문(17 보통 굵기).
TextStyle? settingsTitle(BuildContext context) {
  final text = Theme.of(context).textTheme.titleSmall;
  return isApple(context) ? text?.copyWith(fontSize: Look.settingText, fontWeight: FontWeight.w400) : text;
}

/// 설정 화면의 바탕.
class SettingsBackdrop extends StatelessWidget {
  const SettingsBackdrop({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) =>
      isApple(context) ? PlainBackdrop(child: TwinBackdrop(child: child)) : TwinBackdrop(child: child);
}

/// 설정 묶음 — 흐린 제목 하나와 둥근 판, 안의 줄 사이는 글자 시작점부터 선(design.md 「설정」).
class SettingsGroup extends StatelessWidget {
  const SettingsGroup({
    super.key,
    this.title,
    required this.children,
    this.inset,
    this.flat = false,
    this.icons = true,
    this.footer,
  });

  final String? title;
  final bool flat;
  final List<Widget> children;

  /// 줄 사이 선이 시작하는 x — 기본은 `SettingsRow` 의 글자 시작점. 다른 줄(목록 타일)은 그 글자선을 준다.
  final double? inset;

  /// 줄에 아이콘이 있나. 없으면 선이 글자선(안 여백)에서 시작한다.
  final bool icons;

  /// 판 아래 흐린 설명 — 줄마다 보조글을 달지 않고 묶음에 한 번 적는다.
  final String? footer;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final apple = isApple(context);
    final flat = this.flat && !apple;
    final pad = settingsPad(context);
    final inset = this.inset ??
        (flat
            ? 0
            : !icons
            ? pad
            : apple
            ? pad + Look.rowIcon + Look.rowIconGap
            : pad + Look.tile + 12);
    final rows = Material(
      type: MaterialType.transparency,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          for (final (i, row) in children.indexed) ...[
            if (i > 0)
              apple ? Divider(height: 0.5, thickness: 0.5, indent: inset, endIndent: pad) : Divider(height: 1, indent: inset),
            row,
          ],
        ],
      ),
    );
    final quiet = theme.colorScheme.onSurfaceVariant;
    return Padding(
      padding: const EdgeInsets.only(top: Look.groupGap),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (title != null)
            Padding(
              padding: EdgeInsets.fromLTRB(flat ? 0 : (apple ? pad : 4), 0, 4, Look.groupTitleGap),
              child: Text(
                title!,
                style: theme.textTheme.labelMedium?.copyWith(color: quiet, fontSize: apple ? Look.body : null),
              ),
            ),
          if (flat)
            rows
          else
            Container(clipBehavior: Clip.antiAlias, decoration: settingsCard(context), child: rows),
          if (footer != null)
            Padding(
              padding: EdgeInsets.fromLTRB(apple ? pad : 4, Look.groupTitleGap, apple ? pad : 4, 0),
              child: Text(footer!, style: theme.textTheme.bodySmall?.copyWith(color: quiet)),
            ),
        ],
      ),
    );
  }
}

/// 설정 줄 하나 — 아이콘(아이폰은 강조색 선 그림, 안드로이드는 쌍둥이 물 타일) · 이름 15/600 + 보조 13 · 오른쪽 값·›. 고르기 같은 조작은 [below] 로
/// 줄 아래에. [tone] 은 하늘(짝수)·호박(홀수).
class SettingsRow extends StatelessWidget {
  const SettingsRow({
    super.key,
    this.icon,
    this.mark,
    required this.title,
    this.subtitle,
    this.trailing,
    this.below,
    this.onTap,
    this.tone = 0,
    this.chevron = false,
    this.danger = false,
    this.selected = false,
    this.logo,
    this.flat = false,
    this.value,
  });

  final IconData? icon;
  final SettingsGlyph? mark;

  /// 오른쪽에 흐리게 적는 지금 값(「어둡게」「3대」) — 이름이 먼저고 길면 값이 줄어든다.
  final String? value;

  /// 타일 안에 아이콘 대신 그릴 그림(공급자 로고). 크기는 아이콘과 같다.
  final Widget? logo;
  final String title;
  final String? subtitle;
  final Widget? trailing;
  final Widget? below;
  final VoidCallback? onTap;
  final int tone;
  final bool chevron;
  final bool danger;

  /// 넓은 설정의 왼쪽 목록에서 오른쪽에 열린 페이지 — 고른 칸과 같은 강조 18% 물.
  final bool selected;
  final bool flat;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final (wash, ink) = TwinTone.of(context).pick(tone);
    // 줄마다 색이 다른 네모를 세우던 때는 여덟 색이 한 화면에서 다퉜다 — 아이폰은 강조색 하나의 선 그림이다. 맨 줄도 카드로 간다.
    final apple = isApple(context);
    final flat = this.flat && !apple;
    final plain = apple || flat;
    final iconInk = danger ? scheme.error : (apple ? scheme.primary : ink);
    final iconBox = apple ? Look.rowIcon : (flat ? Look.iconSize : Look.tile);
    final bare = icon == null && mark == null && logo == null;
    final pad = settingsPad(context);
    final row = ConstrainedBox(
      constraints: BoxConstraints(minHeight: apple && subtitle == null ? Look.settingLine : Look.settingRow),
      child: Padding(
        padding: EdgeInsets.symmetric(
          horizontal: flat ? 0 : pad,
          vertical: 10,
        ),
        child: Row(
          children: [
            if (!bare) Container(
              width: iconBox,
              height: iconBox,
              decoration: plain ? null : BoxDecoration(color: danger ? scheme.errorContainer : wash, shape: BoxShape.circle),
              alignment: Alignment.center,
              child:
                  logo ??
                  (mark == null
                      ? Icon(icon, size: Look.iconSize, color: iconInk)
                      : SettingsMark(
                          mark!,
                          size: Look.iconSize,
                          color: iconInk,
                        )),
            ),
            if (!bare) SizedBox(width: apple ? Look.rowIconGap : 12),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: [
                  Text(
                    title,
                    style: settingsTitle(context)?.copyWith(
                      color: danger ? scheme.error : null,
                    ),
                  ),
                  if (subtitle != null) ...[
                    const SizedBox(height: Look.rowGap),
                    Text(
                      subtitle!,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ],
              ),
            ),
            if (value case final value?) ...[
              const SizedBox(width: 12),
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: Look.settingValueMax),
                child: Text(
                  value,
                  textAlign: TextAlign.end,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: apple ? Look.settingText : 14,
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ],
            if (trailing != null) ...[const SizedBox(width: 8), trailing!],
            if (chevron)
              Padding(
                padding: const EdgeInsets.only(left: 4),
                child: isApple(context)
                    ? Icon(CupertinoIcons.chevron_forward, size: 17, color: scheme.onSurfaceVariant.withValues(alpha: 0.6))
                    : Icon(Glyphs.chevron_right_rounded, color: scheme.onSurfaceVariant),
              ),
          ],
        ),
      ),
    );
    final body = below == null
        ? row
        : Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              row,
              Padding(
                padding: EdgeInsets.fromLTRB(pad, 0, pad, Look.cardPad),
                child: below,
              ),
            ],
          );
    // 카드 안 줄은 카드 모서리가 자르니 폭을 다 칠한다 — 알약이면 카드 안에서 떠 보였다.
    final ShapeBorder shape = apple ? const RoundedRectangleBorder() : const StadiumBorder();
    final marked = selected
        ? Ink(
            decoration: ShapeDecoration(
              color: scheme.primary.withValues(alpha: 0.18),
              shape: shape,
            ),
            child: body,
          )
        : body;
    final pressable = onTap == null
        ? marked
        : InkWell(
            onTap: onTap,
            customBorder: shape,
            child: marked,
          );
    return selected
        ? Semantics(container: true, selected: true, child: pressable)
        : pressable;
  }
}

/// 하나를 고르는 줄 — 오른쪽에 지금 값과 위아래 꺾쇠, 누르면 그 자리에서 보기가 펴진다(iOS 설정의 펼침 단추).
class SettingsPick<T> extends StatelessWidget {
  const SettingsPick({
    super.key,
    this.icon,
    required this.title,
    required this.options,
    required this.selected,
    this.onSelect,
    this.none = '직접 맞춤',
    this.art,
  });

  final IconData? icon;
  final String title;
  final List<(T, String)> options;
  final T? selected;

  /// 없으면 지금은 못 고른다(데스크톱에 보내는 중).
  final ValueChanged<T>? onSelect;

  /// [selected] 가 보기에 없을 때의 말.
  final String none;

  /// 보기 이름 앞의 그림.
  final Widget Function(T)? art;

  Future<void> _open(BuildContext context) async {
    final row = context.findRenderObject()! as RenderBox;
    final overlay = Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
    final at = row.localToGlobal(row.size.bottomRight(Offset.zero), ancestor: overlay);
    final picked = await showMenu<int>(
      context: context,
      position: RelativeRect.fromRect(Rect.fromLTWH(at.dx - 24, at.dy - 8, 16, 0), Offset.zero & overlay.size),
      items: [
        for (final (i, (value, label)) in options.indexed)
          PopupMenuItem(
            value: i,
            child: Semantics(
              checked: value == selected,
              child: Row(
                children: [
                  SizedBox(
                    width: 28,
                    child: value == selected
                        ? Align(alignment: Alignment.centerLeft, child: Icon(Glyphs.check, size: 18))
                        : null,
                  ),
                  if (art != null) ...[art!(value), const SizedBox(width: 10)],
                  Flexible(child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis)),
                ],
              ),
            ),
          ),
      ],
    );
    if (picked != null) onSelect?.call(options[picked].$1);
  }

  @override
  Widget build(BuildContext context) => SettingsRow(
    icon: icon,
    title: title,
    value: [for (final (value, label) in options) if (value == selected) label].firstOrNull ?? none,
    trailing: Icon(Glyphs.unfold_more, size: 15, color: Theme.of(context).colorScheme.onSurfaceVariant),
    onTap: onSelect == null ? null : () => unawaited(_open(context)),
  );
}

/// 켜고 끄는 줄.
class SettingsSwitch extends StatelessWidget {
  const SettingsSwitch({super.key, this.icon, required this.title, this.subtitle, required this.value, this.onChanged});

  final IconData? icon;
  final String title;
  final String? subtitle;
  final bool value;
  final ValueChanged<bool>? onChanged;

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: SettingsRow(
      icon: icon,
      title: title,
      subtitle: subtitle,
      trailing: Switch.adaptive(value: value, onChanged: onChanged),
    ),
  );
}

/// 미는 줄 — 이름 · 막대 · 지금 값.
class SettingsSlider extends StatelessWidget {
  const SettingsSlider({
    super.key,
    this.title = '',
    required this.value,
    required this.min,
    required this.max,
    required this.divisions,
    required this.text,
    required this.onChanged,
  });

  final String title, text;
  final double value, min, max;
  final int divisions;

  /// 미는 동안은 `false`, 손을 떼면 `true`.
  final void Function(double value, bool commit) onChanged;

  @override
  Widget build(BuildContext context) {
    final style = settingsTitle(context);
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Look.settingLine),
      child: Padding(
        padding: EdgeInsets.symmetric(horizontal: settingsPad(context)),
        child: Row(
          children: [
            if (title.isNotEmpty) Padding(padding: const EdgeInsets.only(right: 12), child: Text(title, style: style)),
            Expanded(
              child: Slider.adaptive(
                value: value.clamp(min, max),
                min: min,
                max: max,
                divisions: divisions,
                onChanged: (v) => onChanged(v, false),
                onChangeEnd: (v) => onChanged(v, true),
              ),
            ),
            SizedBox(
              width: 84,
              child: Text(
                text,
                textAlign: TextAlign.end,
                maxLines: 1,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  fontSize: Look.body,
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

/// 목록을 못 받았을 때 맨 위 띠 — `danger` 12% 바탕 + 위험색 글, 오른쪽 「다시 시도」.
class ErrorBand extends StatelessWidget {
  const ErrorBand({super.key, required this.text, this.onRetry});

  final String text;
  final VoidCallback? onRetry;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Container(
      margin: const EdgeInsets.only(top: Look.cardGap),
      constraints: const BoxConstraints(minHeight: Look.tap),
      padding: EdgeInsets.only(left: Look.cardPad, right: onRetry == null ? Look.cardPad : 0),
      decoration: BoxDecoration(color: scheme.errorContainer, borderRadius: Look.corners),
      child: Row(
        children: [
          Expanded(
            child: Text(text, style: theme.textTheme.bodySmall?.copyWith(color: scheme.error)),
          ),
          if (onRetry != null)
            TextButton(
              onPressed: onRetry,
              style: TextButton.styleFrom(foregroundColor: scheme.error),
              child: const Text('다시 시도'),
            ),
        ],
      ),
    );
  }
}

/// 대화·명령 목록을 톡 누르면 자판을 내린다 — iOS 는 입력칸 밖을 눌러도 안 내려가 글이 가려진 채였다.
/// 입력칸의 바깥 누름으로 하지 않는 까닭: 쪽을 미는 첫 손가락에 초점이 빠져 새 쪽 입력칸으로 못 옮긴다.
class DismissKeyboard extends StatelessWidget {
  const DismissKeyboard({super.key, required this.child});
  final Widget child;

  @override
  Widget build(BuildContext context) => GestureDetector(
    behavior: HitTestBehavior.translucent,
    onTap: () => FocusManager.instance.primaryFocus?.unfocus(),
    child: child,
  );
}

/// 늘 화면에 보이는 줄(입력줄) — 커서를 보이게 하려는 굴림이 바깥 쪽 넘김까지 번져 화면이 옆으로 밀리지 않게 여기서 멈춘다.
class StayPut extends SingleChildRenderObjectWidget {
  const StayPut({super.key, required super.child});

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderStayPut();
}

class _RenderStayPut extends RenderProxyBox {
  @override
  void showOnScreen({RenderObject? descendant, Rect? rect, Duration duration = Duration.zero, Curve curve = Curves.ease}) {}
}

/// 자식의 높이를 알린다 — 떠 있는 판 뒤로 흐르는 목록이 그만큼 여백을 둔다.
class MeasuredHeight extends SingleChildRenderObjectWidget {
  const MeasuredHeight({super.key, required this.onHeight, required super.child});

  final ValueChanged<double> onHeight;

  @override
  RenderObject createRenderObject(BuildContext context) => _RenderMeasured(onHeight);

  @override
  void updateRenderObject(BuildContext context, covariant RenderObject renderObject) =>
      (renderObject as _RenderMeasured).onHeight = onHeight;
}

class _RenderMeasured extends RenderProxyBox {
  _RenderMeasured(this.onHeight);

  ValueChanged<double> onHeight;
  double? _last;

  @override
  void performLayout() {
    super.performLayout();
    if (size.height == _last) return;
    final height = _last = size.height;
    // 배치 중에는 다시 그리기를 청할 수 없다 — 이 장이 끝나고 알린다.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (attached) onHeight(height);
    });
  }
}

/// 워프의 입력칸 위 맥락 — 지금 폴더와 브랜치. 프롬프트 대신 여기서 어디인지 말한다.
/// 셸의 명령 쪽과 학생의 대화 쪽이 같은 줄을 쓴다. 대화 쪽([colored])은 데스크톱 상태줄과 같은 색으로
/// 폴더·브랜치·모델·effort 를 가르고, 모델 칸을 누르면 바꾸기 시트가 열린다.
class PlaceLine extends StatelessWidget {
  const PlaceLine({
    super.key,
    required this.cwd,
    this.branch,
    this.model,
    this.effort,
    this.harness,
    this.colored = false,
    required this.style,
    this.onTap,
    this.onEngine,
  });

  final String cwd;
  final String? branch;

  /// 학생 칸의 모델(「Opus 5.5 1M」)과 effort — 데스크톱 상태줄이 보이는 것. 셸 칸은 비운다.
  final String? model;
  final String? effort;

  /// 로고를 고르는 하네스(`claude`·`codex`). 비면 모델 이름으로 짐작한다.
  final String? harness;

  /// 데스크톱 상태줄 색을 입힌다 — 셸 칸은 판 글자색 하나로 두는 쪽이 판과 어울린다.
  final bool colored;

  /// 글자색까지 — 셸은 판 글자색 40% 흐림, 대화는 테마의 흐린 글자.
  final TextStyle style;

  /// 있으면 줄 전체가 단추다(셸: 파일 트리 시트) — 높이 [Look.tap], 끝에 펼침 화살표.
  final VoidCallback? onTap;

  /// 있으면 모델 칸이 단추다(대화: 모델·effort 바꾸기 시트).
  final VoidCallback? onEngine;

  @override
  Widget build(BuildContext context) {
    final line = _line(context);
    final tap = onTap;
    if (tap == null) return line;
    return InkWell(
      onTap: tap,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Look.tap),
        child: Row(
          children: [
            Expanded(child: line),
            Padding(
              padding: const EdgeInsets.only(right: Look.pagePad),
              child: Icon(Glyphs.keyboard_arrow_up, size: 16, color: style.color),
            ),
          ],
        ),
      ),
    );
  }

  Widget _line(BuildContext context) {
    final bg = Theme.of(context).colorScheme.surface;
    final base = style.color ?? Theme.of(context).colorScheme.onSurfaceVariant;
    Color ink(Color c) => colored ? enforceContrast(c, bg, 4.5) : base;
    final dir = ink(placeDirColor), git = ink(placeGitColor);
    final hasEngine = _model.isNotEmpty || _effort.isNotEmpty;
    // 좁으면 폴더가 먼저 줄고, 모델 칸·브랜치는 제 몫 안에서 말줄임한다 — 320 폭에서 셋이 넘쳤다.
    Widget row(double w) => Row(
      children: [
        Icon(Glyphs.folder_outlined, size: 14, color: dir),
        const SizedBox(width: 4),
        Flexible(
          child: Text(
            tildePath(cwd),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: style.copyWith(color: dir),
          ),
        ),
        if (branch != null && branch!.isNotEmpty) ...[
          const SizedBox(width: 12),
          Icon(Glyphs.call_split, size: 14, color: git),
          const SizedBox(width: 4),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: hasEngine ? w * .24 : w * .45),
            child: Text(
              branch!,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: style.copyWith(color: git),
            ),
          ),
        ],
        if (hasEngine) ...[
          const SizedBox(width: 10),
          ConstrainedBox(
            constraints: BoxConstraints(maxWidth: w * .62),
            child: _engineChip(context, bg, base),
          ),
        ],
      ],
    );
    return Padding(
      padding: EdgeInsets.fromLTRB(Look.pagePad, onEngine == null ? 4 : 0, Look.pagePad, onEngine == null ? 6 : 0),
      child: LayoutBuilder(
        builder: (context, c) => onEngine == null
            ? row(c.maxWidth)
            : ConstrainedBox(constraints: const BoxConstraints(minHeight: Look.tap), child: row(c.maxWidth)),
      ),
    );
  }

  Widget _engineChip(BuildContext context, Color bg, Color base) {
    final modelInk = colored ? enforceContrast(placeModelColor, bg, 4.5) : base;
    final effortInk = colored ? enforceContrast(effortColor(_effort), bg, 4.5) : base;
    final logo = _logo;
    final logoInk = logo == 'claude' ? claudeBrand : Theme.of(context).colorScheme.onSurface;
    final chip = Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        if (logo != null) ...[
          Image.asset(
            'assets/icons/$logo.png',
            width: 13,
            height: 13,
            color: logoInk,
            colorBlendMode: BlendMode.srcIn,
            errorBuilder: (_, _, _) => const SizedBox.shrink(),
          ),
          const SizedBox(width: 4),
        ],
        if (_model.isNotEmpty)
          Flexible(
            child: Text(
              _model,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: style.copyWith(color: modelInk, fontWeight: FontWeight.w600),
            ),
          ),
        if (_effort.isNotEmpty) ...[
          const SizedBox(width: 5),
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
            decoration: BoxDecoration(
              color: effortInk.withValues(alpha: colored ? 0.14 : 0.0),
              borderRadius: BorderRadius.circular(4),
            ),
            child: Text(
              _effort,
              maxLines: 1,
              style: style.copyWith(color: effortInk, fontWeight: FontWeight.w600),
            ),
          ),
        ],
        if (onEngine != null) ...[
          const SizedBox(width: 2),
          Icon(Glyphs.expand_more, size: 14, color: modelInk),
        ],
      ],
    );
    final tap = onEngine;
    if (tap == null) return chip;
    return Material(
      type: MaterialType.transparency,
      child: InkWell(
        onTap: tap,
        borderRadius: BorderRadius.circular(Look.radiusSm),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 8),
          child: chip,
        ),
      ),
    );
  }

  String get _model => model?.trim() ?? '';
  String get _effort => effort?.trim() ?? '';

  /// 로고 그림 이름 — 하네스가 먼저, 없으면 모델 이름(GPT 면 OpenAI 로고).
  String? get _logo {
    switch (harness) {
      case 'claude':
        return 'claude';
      case 'codex':
        return 'codex';
    }
    final m = _model.toLowerCase();
    if (m.isEmpty) return null;
    return m.startsWith('gpt') || m.startsWith('o3') || m.startsWith('o4') ? 'codex' : 'claude';
  }
}

/// 데스크톱 상태줄(`SL_C_DIR`·`SL_C_GIT`·`SL_C_MODEL`·`SL_EFFORT_HEX`)과 같은 색.
const placeDirColor = Color(0xffbb9af7);
const placeGitColor = Color(0xff73daca);
const placeModelColor = Color(0xff7aa2f7);
Color effortColor(String level) => switch (level.toLowerCase()) {
  'low' => const Color(0xff565f89),
  'medium' => const Color(0xff7aa2f7),
  'high' => const Color(0xffe0af68),
  'xhigh' => const Color(0xfff7768e),
  'max' => const Color(0xffbb9af7),
  _ => const Color(0xff7aa2f7),
};

/// 옆으로 미는 키 줄 — 터미널 키 줄과 화면 거울 조작 줄.
class KeyRow extends StatelessWidget {
  const KeyRow({super.key, required this.keys});

  final List<Widget> keys;

  @override
  Widget build(BuildContext context) => SizedBox(
    height: 56,
    child: ListView.separated(
      scrollDirection: Axis.horizontal,
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
      itemCount: keys.length,
      separatorBuilder: (_, _) => const SizedBox(width: 8),
      itemBuilder: (_, i) => keys[i],
    ),
  );
}

/// 키 그림 — `assets/icons/keys/` 의 선 그림(24 칸, 선 1.8)을 한 크기로. 설정 메뉴 그림과 같은 결이다.
class KeyGlyph extends StatelessWidget {
  const KeyGlyph(this.asset, {super.key, this.color});

  final String asset;
  final Color? color;

  @override
  Widget build(BuildContext context) => ExcludeSemantics(
    child: SvgPicture.asset(
      asset,
      width: Look.iconSize,
      height: Look.iconSize,
      colorFilter: ColorFilter.mode(color ?? Theme.of(context).colorScheme.onSurface, BlendMode.srcIn),
    ),
  );
}

/// 키 줄의 알약 판 하나 — 뜻이 같은 키를 테 없는 그림 단추로 담는다. 판 사이 틈이 묶음을 가른다. 키마다 네모 칩을
/// 두르면 열두 개가 같은 무게로 늘어서 어디가 화살표인지 한눈에 안 들어왔다.
class KeyPad extends StatelessWidget {
  const KeyPad({super.key, required this.children});

  final List<Widget> children;

  @override
  Widget build(BuildContext context) => PlateBox(
    decoration: TwinTone.of(context).plate(BorderRadius.circular(Look.tap)),
    child: Padding(
      padding: EdgeInsets.symmetric(horizontal: children.length > 1 ? Look.keyPadInset : 0),
      child: Row(mainAxisSize: MainAxisSize.min, children: children),
    ),
  );
}

/// 알약 판 안의 키 하나 — 누름 44, 그림 20. 그림으로 뜻이 안 서는 키(글자·숫자·F 키)만 [text] 로 쓴다.
/// 켜진 키(ctrl·수정키·드래그)는 강조 18% 바탕 위 강조색.
class KeyPadButton extends StatelessWidget {
  const KeyPadButton({
    super.key,
    required this.name,
    this.glyph,
    this.text,
    required this.onTap,
    this.selected = false,
  }) : termKey = null,
       assert((glyph == null) != (text == null));

  /// 터미널 키 줄의 키.
  KeyPadButton.term(TermKey this.termKey, {super.key, required this.onTap, this.selected = false})
    : name = termKey.title,
      glyph = termKey.asset,
      text = null;

  final TermKey? termKey;

  /// 읽어 주는 이름.
  final String name;
  final String? glyph;
  final String? text;
  final VoidCallback onTap;
  final bool selected;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final ink = selected ? scheme.primary : scheme.onSurface;
    final glyph = this.glyph;
    Widget face = ConstrainedBox(
      constraints: const BoxConstraints(minWidth: Look.keyOnDot, minHeight: Look.keyOnDot),
      child: Padding(
        padding: EdgeInsets.symmetric(horizontal: glyph == null ? Look.keyTextPad : 0),
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          child: glyph != null
              ? KeyGlyph(glyph, color: ink)
              : Text(
                  text!,
                  style: TextStyle(fontFamily: 'TermMono', fontSize: Look.sub, color: ink),
                ),
        ),
      ),
    );
    if (selected) {
      face = DecoratedBox(
        decoration: ShapeDecoration(shape: const StadiumBorder(), color: scheme.primary.withValues(alpha: 0.18)),
        child: face,
      );
    }
    return Semantics(
      label: name,
      button: true,
      selected: selected,
      onTap: onTap,
      excludeSemantics: true,
      child: InkResponse(
        onTap: onTap,
        radius: Look.tap / 2,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minWidth: Look.tap, minHeight: Look.tap),
          child: Center(widthFactor: 1, heightFactor: 1, child: face),
        ),
      ),
    );
  }
}

/// 키 줄의 단추 하나.
class KeyChip extends StatelessWidget {
  const KeyChip({
    super.key,
    this.label,
    this.icon,
    required this.onTap,
    this.selected = false,
    this.semanticLabel,
  });

  final String? label;
  final IconData? icon;
  final VoidCallback onTap;
  final bool selected;

  /// 읽어 주는 이름 — 아이콘 키(화살표·지우기)는 그림뿐이라 이게 없으면 이름 없는 단추가 된다.
  final String? semanticLabel;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    // 쌍둥이 결 — 테 없이 톤 채움, 켜진 ctrl 은 강조 물·글자.
    final ink = selected ? scheme.primary : scheme.onSurface;
    final tone = TwinTone.of(context);
    final chip = PlateBox(
      decoration: tone.plate(
        Look.corners,
        color: selected ? Color.alphaBlend(scheme.primary.withValues(alpha: 0.18), tone.card) : null,
      ),
      child: InkWell(
        onTap: onTap,
        borderRadius: Look.corners,
        child: Container(
          constraints: const BoxConstraints(minWidth: Look.tap, minHeight: Look.tap),
          padding: const EdgeInsets.symmetric(horizontal: 10),
          alignment: Alignment.center,
          child: icon != null
              ? Icon(icon, size: Look.iconSize, color: ink)
              : Text(
                  label!,
                  style: TextStyle(
                    fontFamily: 'TermMono',
                    fontSize: Look.sub,
                    color: ink,
                  ),
                ),
        ),
      ),
    );
    final name = semanticLabel;
    if (name == null) return chip;
    return Semantics(
      label: name,
      button: true,
      selected: selected,
      onTap: onTap,
      excludeSemantics: true,
      child: chip,
    );
  }
}
