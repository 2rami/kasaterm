import 'last_screen.dart';
import 'account_prefs.dart';
import 'dart:async';

import 'package:flutter/cupertino.dart' show CupertinoIcons, CupertinoThemeData;
import 'package:flutter/foundation.dart' show defaultTargetPlatform, kIsWeb;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show SystemUiOverlayStyle;

import 'background_grace.dart';
import 'connection.dart';
import 'device_roster.dart';
import 'contrast.dart';
import 'app_link.dart';
import 'attachments.dart';
import 'approvals.dart';
import 'desktop_palette.dart';
import 'home_widget.dart';
import 'hub_prefs.dart';
import 'hub_snapshot.dart';
import 'kasanet.dart';
import 'launch_look.dart';
import 'glass.dart';
import 'look.dart';
import 'plate.dart';
import 'network_watch.dart';
import 'push.dart';
import 'relay_account.dart' show AccountSession;
import 'resume_spot.dart';
import 'screens/approval_screen.dart';
import 'screens/device_join.dart';
import 'screens/claude_accounts.dart';
import 'screens/connect.dart';
import 'screens/dev_server.dart';
import 'screens/conversation_view.dart';
import 'screens/hub.dart';
import 'documents/documents_tab.dart';
import 'screens/offline_hub.dart';
import 'screens/pad_split.dart';
import 'screens/share_page.dart';
import 'screens/share_target.dart';
import 'screens/terminal.dart';
import 'screens/last_screens.dart';
import 'server.dart';
import 'share_link.dart';
import 'term_type_prefs.dart';
import 'theme_prefs.dart';
import 'app_icon.dart';
import 'twins_loading.dart';
import 'room_faces.dart';
import 'weather/store.dart';

final navigatorKey = GlobalKey<NavigatorState>();

/// 붙은 기계의 색. MaterialApp 의 테마로 들어가야 한다 — RootScreen 안에서 Theme 으로
/// 감싸면 Navigator 가 위에 올리는 학생 화면(다른 라우트)에는 안 닿아, 허브만 데스크톱
/// 색이고 상단 바·키 줄·입력창은 기본 흰색으로 남았다.
final designTokens = ValueNotifier<DesignTokens?>(null);

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  if (openShareLine() case final line?) {
    unawaited(termType.ensureLoaded());
    runApp(KasatermApp(home: SharePage(line: line, onTokens: (tokens) => designTokens.value = tokens)));
    return;
  }
  AppLinkObserver.instance.install();
  await launchLook.restore(phoneThemeMode, designTokens);
  launchLook.keep(phoneThemeMode, designTokens);
  unawaited(termType.ensureLoaded());
  runApp(const KasatermApp());
}

ThemeData buildTheme(Brightness brightness) {
  final dark = brightness == Brightness.dark;
  return buildThemeFrom(
    brightness: brightness,
    primary: dark ? const Color(0xff7ab8ff) : const Color(0xff326fb8),
    onPrimary: dark ? const Color(0xff0f1b2d) : Colors.white,
    error: dark ? const Color(0xffff7a93) : const Color(0xffc4304f),
    surface: dark ? const Color(0xff16243a) : Colors.white,
    onSurface: dark ? const Color(0xffe6eef8) : const Color(0xff15294a),
    surfaceHigh: dark ? const Color(0xff213247) : const Color(0xffe3eefb),
    onSurfaceVariant: dark ? const Color(0xffa9b8cf) : const Color(0xff5b6b8a),
    outline: dark ? const Color(0xff2a3b55) : const Color(0xffd6e0ee),
    background: dark ? const Color(0xff0f1b2d) : const Color(0xfff5f9ff),
  );
}

/// 데스크톱이 지금 쓰는 색 — 허브·상단 바·입력창까지 같은 얼굴이 된다.
ThemeData themeFromTokens(DesignTokens t) => buildThemeFrom(
  brightness: t.dark ? Brightness.dark : Brightness.light,
  primary: Color(t.accent),
  onPrimary: Color(t.onAccent),
  error: Color(t.danger),
  surface: Color(t.surface),
  onSurface: Color(t.text),
  surfaceHigh: Color(t.surfaceHover),
  onSurfaceVariant: Color(t.textDim),
  outline: Color(t.border),
  background: groundOf(t),
);

ThemeData buildThemeFrom({
  required Brightness brightness,
  required Color primary,
  required Color onPrimary,
  required Color error,
  required Color surface,
  required Color onSurface,
  required Color surfaceHigh,
  required Color onSurfaceVariant,
  required Color outline,
  required Color background,
}) {
  // 아이폰은 iOS 기본 글꼴(SF·Apple SD 산돌고딕 Neo)과 iOS 부품을 입는다(design.md 「iOS 부품」).
  final apple = defaultTargetPlatform == TargetPlatform.iOS;
  // 웹은 폰의 기본 글꼴을 못 쓴다 — 비워 두면 구글에서 글꼴을 받아 온다.
  final font = apple && !kIsWeb ? null : 'Pretendard';
  // 모든 토큰을 채운다 — 비워 두면 Material 이 글자색·원색으로 떨어뜨려 방 상자 테가 글자색 60%,
  // 경고 띠가 원색 빨강으로 그려졌다(2026-09-29).
  final scheme = ColorScheme(
    brightness: brightness,
    primary: primary,
    onPrimary: onPrimary,
    secondary: primary,
    onSecondary: onPrimary,
    error: error,
    onError: Colors.white,
    errorContainer: Color.alphaBlend(error.withValues(alpha: Look.dangerTint), background),
    onErrorContainer: error,
    surface: surface,
    onSurface: onSurface,
    surfaceContainerLowest: background,
    surfaceContainerLow: Color.alphaBlend(surface.withValues(alpha: 0.5), background),
    surfaceContainer: surface,
    surfaceContainerHigh: surfaceHigh,
    surfaceContainerHighest: surfaceHigh,
    onSurfaceVariant: onSurfaceVariant,
    outline: outline,
    outlineVariant: outline,
    // 스낵바 띠는 뒤집은 면이다. 비워 두면 단추 글자(inversePrimary)가 onPrimary 로 떨어져 다크의 밝은 띠 위 흰 글자가
    // 묻혔다(2026-12-17). 띠 위 글자·단추는 띠와 4.5:1.
    inverseSurface: onSurface,
    onInverseSurface: enforceContrast(surface, onSurface, 4.5),
    inversePrimary: enforceContrast(primary, onSurface, 4.5),
  );
  // 앱에서는 폰이 없는 글자를 알아서 채운다. 웹에는 그 뒤가 없어 싣고 있는 글꼴을 차례로 댄다.
  const spare = kIsWeb ? ['TermHangul', 'TermSymbol', 'TermMono'] : null;
  final base = ThemeData(brightness: brightness, fontFamily: font, fontFamilyFallback: spare, useMaterial3: true).textTheme;
  TextStyle? t(TextStyle? s, double size, FontWeight w, [double? height]) =>
      s?.copyWith(fontSize: size, fontWeight: w, height: height, color: onSurface, letterSpacing: 0);
  final text = base.copyWith(
    titleLarge: t(base.titleLarge, Look.title, FontWeight.w600),
    titleMedium: t(base.titleMedium, Look.group, FontWeight.w600),
    titleSmall: t(base.titleSmall, Look.body, FontWeight.w600),
    bodyLarge: t(base.bodyLarge, Look.body, FontWeight.w400, 1.4),
    bodyMedium: t(base.bodyMedium, Look.body, FontWeight.w400, 1.4),
    bodySmall: t(base.bodySmall, Look.sub, FontWeight.w400),
    labelLarge: t(base.labelLarge, Look.body, FontWeight.w600),
    labelMedium: t(base.labelMedium, Look.sub, FontWeight.w600),
    labelSmall: t(base.labelSmall, Look.chip, FontWeight.w600),
  );
  final line = BorderSide(color: outline);
  final corners = RoundedRectangleBorder(borderRadius: Look.corners);
  // iOS 단추는 알약이다(Rex·iOS 26 단추와 같은 결).
  final OutlinedBorder buttonShape = apple ? const StadiumBorder() : corners;
  const pill = StadiumBorder();
  final press = WidgetStatePropertyAll(onSurface.withValues(alpha: Look.pressTint));
  final tone = Color.alphaBlend(surfaceHigh, background);
  final twin = TwinTone.on(brightness: brightness, surfaceHigh: surfaceHigh, background: background);
  // 쌍둥이 결 — 테 없이 채운다. 주 동작은 강조 채움, 일반은 옅은 톤 채움(design.md 「쌍둥이 결」).
  ButtonStyle filled(Color fill, Color ink) => ButtonStyle(
    backgroundColor: WidgetStateProperty.resolveWith(
      (s) => s.contains(WidgetState.disabled) ? tone.withValues(alpha: 0.6) : fill,
    ),
    foregroundColor: WidgetStateProperty.resolveWith(
      (s) => s.contains(WidgetState.disabled) ? onSurfaceVariant : ink,
    ),
    side: const WidgetStatePropertyAll(BorderSide.none),
    overlayColor: press,
    shape: WidgetStatePropertyAll(buttonShape),
    minimumSize: const WidgetStatePropertyAll(Size(Look.tap, Look.buttonH)),
    padding: const WidgetStatePropertyAll(EdgeInsets.symmetric(horizontal: Look.buttonPadX)),
    textStyle: WidgetStatePropertyAll(text.labelLarge),
    elevation: const WidgetStatePropertyAll(0),
  );
  return ThemeData(
    fontFamily: font,
    fontFamilyFallback: spare,
    useMaterial3: true,
    // iOS 는 누를 때 물결이 퍼지지 않는다 — 눌린 동안 옅게 덮이기만 한다.
    splashFactory: apple ? NoSplash.splashFactory : null,
    cupertinoOverrideTheme: apple
        ? CupertinoThemeData(
            brightness: brightness,
            primaryColor: primary,
            primaryContrastingColor: onPrimary,
            scaffoldBackgroundColor: background,
            barBackgroundColor: background.withValues(alpha: 0.86),
          )
        : null,
    colorScheme: scheme,
    textTheme: text,
    extensions: [twin],
    scaffoldBackgroundColor: background,
    canvasColor: background,
    // 앱바 아래 선은 없다 — 바탕이 앱바 뒤까지 이어진다. 투명한 앱바는 상태줄 글자색을 바탕으로 못 잰다 —
    // 밝은 테마에서 시계·배터리가 흰 글자로 사라졌다.
    appBarTheme: AppBarTheme(
      systemOverlayStyle: brightness == Brightness.dark ? SystemUiOverlayStyle.light : SystemUiOverlayStyle.dark,
      backgroundColor: background,
      foregroundColor: onSurface,
      elevation: 0,
      scrolledUnderElevation: 0,
      centerTitle: apple,
      toolbarHeight: Look.appBarH,
      titleTextStyle: text.titleLarge,
    ),
    tabBarTheme: TabBarThemeData(
      labelColor: primary,
      unselectedLabelColor: onSurfaceVariant,
      labelStyle: text.labelLarge,
      unselectedLabelStyle: text.labelLarge?.copyWith(fontWeight: FontWeight.w400),
      dividerColor: outline,
      indicatorSize: TabBarIndicatorSize.label,
      indicator: UnderlineTabIndicator(
        borderSide: BorderSide(color: primary, width: 3),
        borderRadius: const BorderRadius.vertical(top: Radius.circular(3)),
      ),
      splashFactory: NoSplash.splashFactory,
      overlayColor: press,
    ),
    dividerTheme: DividerThemeData(color: outline, space: 1, thickness: 1),
    cardTheme: CardThemeData(
      elevation: 0,
      color: twin.card,
      shape: PlateShape(borderRadius: Look.cardCorners, dark: twin.dark),
      margin: EdgeInsets.zero,
    ),
    listTileTheme: ListTileThemeData(
      minTileHeight: Look.row1,
      minVerticalPadding: 8,
      contentPadding: const EdgeInsets.symmetric(horizontal: Look.pagePad),
      iconColor: onSurfaceVariant,
      titleTextStyle: text.bodyLarge,
      subtitleTextStyle: text.bodySmall?.copyWith(color: onSurfaceVariant),
      shape: corners,
    ),
    inputDecorationTheme: InputDecorationTheme(
      filled: true,
      fillColor: tone,
      hintStyle: TextStyle(color: onSurfaceVariant),
      floatingLabelBehavior: FloatingLabelBehavior.never,
      border: OutlineInputBorder(borderRadius: Look.corners, borderSide: BorderSide.none),
      enabledBorder: OutlineInputBorder(borderRadius: Look.corners, borderSide: BorderSide.none),
      focusedBorder: OutlineInputBorder(
        borderRadius: Look.corners,
        borderSide: BorderSide(color: primary, width: 1.5),
      ),
      constraints: const BoxConstraints(minHeight: Look.tap),
      contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
    ),
    filledButtonTheme: FilledButtonThemeData(style: filled(primary, onPrimary)),
    outlinedButtonTheme: OutlinedButtonThemeData(style: filled(tone, onSurface)),
    elevatedButtonTheme: ElevatedButtonThemeData(style: filled(tone, onSurface)),
    textButtonTheme: TextButtonThemeData(
      style: ButtonStyle(
        foregroundColor: WidgetStatePropertyAll(primary),
        overlayColor: press,
        shape: WidgetStatePropertyAll(buttonShape),
        minimumSize: const WidgetStatePropertyAll(Size(Look.tap, Look.buttonH)),
        textStyle: WidgetStatePropertyAll(text.labelLarge),
      ),
    ),
    iconButtonTheme: IconButtonThemeData(
      style: IconButton.styleFrom(
        foregroundColor: onSurface,
        minimumSize: const Size(Look.tap, Look.tap),
        iconSize: Look.iconSize,
        shape: apple ? const CircleBorder() : corners,
      ),
    ),
    // 알약 분할 — 고른 칸만 강조 물을 깐다. 테는 바깥 한 줄.
    segmentedButtonTheme: SegmentedButtonThemeData(
      style: ButtonStyle(
        backgroundColor: WidgetStateProperty.resolveWith(
          (s) => s.contains(WidgetState.selected) ? primary.withValues(alpha: 0.16) : Colors.transparent,
        ),
        foregroundColor: WidgetStateProperty.resolveWith(
          (s) => s.contains(WidgetState.selected) ? primary : onSurfaceVariant,
        ),
        side: WidgetStatePropertyAll(line),
        overlayColor: press,
        shape: const WidgetStatePropertyAll(pill),
        minimumSize: const WidgetStatePropertyAll(Size(Look.tap, Look.buttonH)),
        textStyle: WidgetStatePropertyAll(text.labelLarge),
      ),
    ),
    chipTheme: ChipThemeData(
      // M3 는 고른 칩을 color 로 채운다 — 고른 것만 강조 물, 나머지는 톤.
      color: WidgetStateProperty.resolveWith(
        (s) => s.contains(WidgetState.selected) ? primary.withValues(alpha: 0.16) : tone,
      ),
      backgroundColor: tone,
      selectedColor: primary.withValues(alpha: 0.16),
      disabledColor: tone,
      checkmarkColor: primary,
      side: WidgetStateBorderSide.resolveWith(
        (s) => s.contains(WidgetState.selected) ? BorderSide(color: primary) : BorderSide.none,
      ),
      labelStyle: text.labelMedium?.copyWith(color: onSurface),
      secondaryLabelStyle: text.labelMedium?.copyWith(color: primary),
      shape: pill,
      padding: const EdgeInsets.symmetric(horizontal: Look.chipPadX),
    ),
    checkboxTheme: CheckboxThemeData(
      fillColor: WidgetStateProperty.resolveWith(
        (s) => s.contains(WidgetState.selected) ? primary : Colors.transparent,
      ),
      checkColor: WidgetStatePropertyAll(onPrimary),
      side: WidgetStateBorderSide.resolveWith(
        (s) => BorderSide(color: s.contains(WidgetState.selected) ? primary : outline, width: 1.5),
      ),
    ),
    switchTheme: SwitchThemeData(
      trackColor: WidgetStateProperty.resolveWith(
        (s) => s.contains(WidgetState.selected) ? primary : tone,
      ),
      trackOutlineColor: const WidgetStatePropertyAll(Colors.transparent),
      thumbColor: WidgetStateProperty.resolveWith(
        (s) => s.contains(WidgetState.selected) ? onPrimary : onSurfaceVariant,
      ),
    ),
    // 대화상자·시트는 둥근 판이다 — 안의 주 동작 채움은 ModalLook 이 맡는다.
    dialogTheme: DialogThemeData(
      backgroundColor: twin.card,
      shape: PlateShape(borderRadius: BorderRadius.circular(Look.dialogRadius), dark: twin.dark),
      titleTextStyle: text.titleLarge,
      contentTextStyle: text.bodyMedium,
    ),
    bottomSheetTheme: BottomSheetThemeData(
      // iOS 시트의 손잡이는 짧고 옅은 회색 알약이다.
      dragHandleColor: apple ? onSurfaceVariant.withValues(alpha: 0.35) : null,
      dragHandleSize: apple ? const Size(36, 5) : null,
      backgroundColor: background,
      shape: PlateShape(
        borderRadius: const BorderRadius.vertical(top: Radius.circular(Look.sheetRadius)),
        dark: twin.dark,
      ),
    ),
    // iOS 는 Rex·iOS 풀다운 메뉴처럼 테두리 없이 크게 둥글고 그림자로 뜬 판, 줄 글자는 본문 크기다.
    popupMenuTheme: apple
        ? PopupMenuThemeData(
            color: twin.card,
            shape: PlateShape(borderRadius: BorderRadius.circular(Look.appleMenuRadius), dark: twin.dark),
            elevation: 12,
            shadowColor: Colors.black.withValues(alpha: 0.35),
            textStyle: text.bodyLarge,
            menuPadding: const EdgeInsets.symmetric(vertical: 6),
          )
        : PopupMenuThemeData(
            color: twin.card,
            shape: PlateShape(borderRadius: Look.corners, dark: twin.dark),
            textStyle: text.bodyMedium,
          ),
    progressIndicatorTheme: ProgressIndicatorThemeData(color: primary, linearTrackColor: Colors.transparent),
    snackBarTheme: SnackBarThemeData(
      behavior: SnackBarBehavior.floating,
      shape: apple ? const StadiumBorder() : RoundedRectangleBorder(borderRadius: Look.corners),
    ),
    // iOS 26 앱바의 뒤로·닫기는 유리 동그라미 안의 꺾쇠·엑스다(Rex 와 같은 결).
    actionIconTheme: apple
        ? ActionIconThemeData(
            backButtonIconBuilder: (_) => const _AppleBarGlyph(CupertinoIcons.chevron_back),
            closeButtonIconBuilder: (_) => const _AppleBarGlyph(CupertinoIcons.xmark),
          )
        : null,
    badgeTheme: const BadgeThemeData(largeSize: 18, padding: EdgeInsets.symmetric(horizontal: 5)),
  );
}

/// 「데스크톱 따라감」이면 데스크톱 밝기 그대로, 밝게·어둡게를 골랐으면 같은 팔레트를 그 밝기로
/// 뒤집어 입는다 — 어느 쪽이든 데스크톱과 같은 테마다. 색을 못 받았을 때만 폰 기본 얼굴.
({ThemeMode mode, ThemeData light, ThemeData dark}) appThemes(
  ThemeMode mode,
  DesignTokens? tokens,
) => (
  mode: mode == ThemeMode.system && tokens != null
      ? (tokens.looksDark ? ThemeMode.dark : ThemeMode.light)
      : mode,
  light: tokens == null
      ? buildTheme(Brightness.light)
      : themeFromTokens(tokens.inBrightness(dark: false)),
  dark: tokens == null
      ? buildTheme(Brightness.dark)
      : themeFromTokens(tokens.inBrightness(dark: true)),
);

class KasatermApp extends StatelessWidget {
  const KasatermApp({super.key, this.home = const RootScreen()});

  final Widget home;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<ThemeMode>(
    valueListenable: phoneThemeMode,
    builder: (context, mode, _) => ValueListenableBuilder<DesignTokens?>(
      valueListenable: designTokens,
      builder: (context, tokens, _) {
        final themes = appThemes(mode, tokens);
        return MaterialApp(
          navigatorKey: navigatorKey,
          debugShowCheckedModeBanner: false,
          title: 'KASA Mobile',
          themeMode: themes.mode,
          theme: themes.light,
          darkTheme: themes.dark,
          home: home,
        );
      },
    ),
  );
}

/// 저장된 주소가 있으면 학생 허브, 없으면 연결 화면. 주소를 바꾸거나 지우면 다시 여기로.
class RootScreen extends StatefulWidget {
  const RootScreen({super.key});

  @override
  State<RootScreen> createState() => _RootScreenState();
}

class _RootScreenState extends State<RootScreen> with WidgetsBindingObserver {
  final _connection = ConnectionController();
  Server? _boundServer;
  AppLink? _pendingLink;

  /// 앱이 거둬지기 전에 보던 학생 화면 — 연결이 서면 그리로 돌아간다.
  ResumeSpot? _spot;

  String? _offlineScope;

  /// 지난 허브 — 계정(옛 주소면 그 주소)마다 따로 두고, 로그아웃하면 지운다.
  final _snapshots = HubSnapshots.shared;
  String? _hubScope;

  /// [_hubScope] 의 파일을 다 읽었다 — 그 전엔 대기 화면을 잠깐 비추지 않게 쌍둥이를 둔다.
  String? _hubLoaded;

  /// 파일 읽기가 이만큼 넘게 걸리면 기다리지 않고 대기 화면으로 — 다 읽으면 그때 허브로 바뀐다.
  static const _hubReadWait = Duration(seconds: 1);
  Timer? _hubWait;

  /// 검증용: 빌드 때 `KASA_OPEN_PANE`(과 `KASA_OPEN_MACHINE`)을 주면 켜자마자 그 학생
  /// 화면을 연다 — 시뮬레이터는 탭을 못 보내니 링크와 같은 길로 화면을 꺼내 본다.
  static const _openPane = String.fromEnvironment('KASA_OPEN_PANE');
  static const _openMachine = String.fromEnvironment('KASA_OPEN_MACHINE');

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    BackgroundGrace.instance
      ..attach()
      ..onReturn = _freshRoutes;
    NetworkWatch.instance
      ..attach()
      ..addListener(_freshRoutes);
    phoneThemeSync.bind(null);
    weather.bind(null);
    unawaited(accountPrefs.load());
    _connection.addListener(_changed);
    _connection.beforeDisconnect = PushBridge.instance.unbind;
    PushBridge.instance.onPush = _prefetchPushed;
    unawaited(PushBridge.instance.unbind());
    _connection.restore(bakedRoot: _baked, preferBaked: _preferBaked);
    unawaited(_takeSpot());
    AppLinkObserver.instance.attach(_openLink);
    unawaited(_takePendingShare());
    ApprovalCenter.instance.onNew = _announceApproval;
    DeviceJoins.instance.onNew = _announceDevice;
    if (_openApproval.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => unawaited(_openLink(AppLink(approval: _openApproval))),
      );
    }
    if (_openPane.isNotEmpty) {
      _openLink(
        AppLink(
          pane: _openPane,
          machine: _openMachine.isEmpty ? null : _openMachine,
        ),
      );
    }
  }

  /// 묶어 둔 연결을 버리고 카사넷 길을 다시 찾는다 — 앱으로 돌아왔거나 켠 채 망이 바뀌었을 때.
  void _freshRoutes() {
    _connection.server?.freshConnections();
    KasanetRouter.resumed();
  }

  /// 알림이 온 학생의 대화 첫 화면을 지금 받아 둔다 — 눌러 들어가면 새 대화가 바로 보인다.
  Future<bool> _prefetchPushed(String pane, String? machine) async {
    final server = _connection.server;
    if (server == null || server.isClosed) return false;
    // 뒤에 있는 동안 망이 바뀌었으면 카사넷 직통 입구가 옛것이다.
    if (!BackgroundGrace.instance.live) KasanetRouter.resumed();
    final got = LastScreens.of(server).fetch(pane, machine: machine);
    // 홈 화면 위젯은 앱이 적어 준 것만 보인다 — 깨어난 김에 누가 기다리는지도 새로 적는다.
    await HomeWidgetFeed.instance.pull?.call().catchError((Object _) {});
    return got;
  }

  @override
  void dispose() {
    PushBridge.instance.onPush = null;
    ApprovalCenter.instance.onNew = null;
    DeviceJoins.instance.onNew = null;
    BackgroundGrace.instance.onReturn = null;
    NetworkWatch.instance.removeListener(_freshRoutes);
    _approvalBanner?.remove();
    AppLinkObserver.instance.detach();
    _hubWait?.cancel();
    _connection.removeListener(_changed);
    _connection.dispose();
    phoneThemeSync.unbind();
    phoneAppIconSync.unbind();
    accountPrefs.unbind();
    weather.unbind();
    WidgetsBinding.instance.removeObserver(this);
    PushBridge.instance.unbind();
    super.dispose();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    phoneAppIconSync.setForeground(state == AppLifecycleState.resumed);
    accountPrefs.setForeground(state == AppLifecycleState.resumed);
    if (state == AppLifecycleState.paused || state == AppLifecycleState.hidden) {
      ApprovalCenter.instance.setForeground(false);
      DeviceJoins.instance.setForeground(false);
      // 뒤로 간 앱은 언제 거둬질지 모른다 — 묶어 둔 지난 허브 쓰기를 지금 끝낸다.
      unawaited(_snapshots.flush());
    }
    if (state == AppLifecycleState.resumed) {
      ApprovalCenter.instance.setForeground(true);
      DeviceJoins.instance.setForeground(true);
      unawaited(PushBridge.instance.retryCleanup());
      unawaited(_takePendingShare());
      if (_connection.server case final server?) unawaited(PushBridge.reconcile(server));
      if (_connection.server == null) unawaited(_connection.retry());
    }
  }

  /// 링크·알림·검증 손잡이로 켜졌으면 그쪽이 먼저다 — 이미 다른 화면을 열었으면 끼어들지 않는다.
  Future<void> _takeSpot() async {
    final spot = await const ResumeSpotStore().take();
    if (!mounted || spot == null || !spot.freshAt(DateTime.now())) return;
    _spot = spot;
    _resumeSpot();
  }

  void _resumeSpot() {
    final spot = _spot;
    final server = _connection.server;
    if (spot == null || server == null || server.isClosed) return;
    _spot = null;
    if (spot.scope != server.resumeScope ||
        _pendingLink != null ||
        _openPane.isNotEmpty ||
        _openApproval.isNotEmpty ||
        (navigatorKey.currentState?.canPop() ?? true)) {
      return;
    }
    unawaited(_openLink(AppLink(pane: spot.pane, machine: spot.machine), spot: spot));
  }

  Future<void> _openLink(AppLink link, {ResumeSpot? spot}) async {
    if (link.approval case final id?) {
      if (_connection.account == null) {
        if (_connection.phase != ConnectionPhase.signedOut) _pendingLink = link;
        return;
      }
      _showApproval(id);
      return;
    }
    final server = _connection.server;
    // Links navigate the current session; they cannot install credentials.
    if (server == null || server.isClosed) {
      if (_connection.phase != ConnectionPhase.signedOut) _pendingLink = link;
      return;
    }
    final url = Uri.tryParse(link.url ?? '');
    final nav = navigatorKey.currentState;
    if (link.agentAccounts) {
      if (nav == null) { _pendingLink = link; return; }
      nav.popUntil((route) => route.isFirst);
      unawaited(nav.push(MaterialPageRoute<void>(builder: (_) => ClaudeAccountsScreen(server: server))));
      return;
    }
    if (url != null && url.hasScheme && nav != null) {
      await openShownLink(nav, server, url, machine: link.machine);
      return;
    }
    if (link.share case final id?) {
      await _receiveShare(server, id);
      return;
    }
    final pane = link.pane;
    if (pane == null) return;
    final List<Pane> panes;
    Note? note;
    try {
      if (link.notificationId case final id?) {
        await server.markNotesRead(ids: [id], machine: link.machine);
        note = await server.notificationNote(id, machine: link.machine);
        if (note == null) return;
      }
      panes = await server.panes(machine: link.machine);
    } on ServerException {
      return;
    }
    final found = panes.where((p) => note?.matchesPane(p) ?? p.id == pane).firstOrNull;
    if (found == null ||
        nav == null ||
        !mounted ||
        server.isClosed ||
        _connection.server != server) {
      return;
    }
    final s = server;
    nav.popUntil((r) => r.isFirst);
    RoomHost.current?.arrived(found);
    PadSplit.openOrPush(
      nav,
      found.viewKey,
      // 스크롤 자리는 격자 얘기라 그 링크만 터미널 쪽으로 연다.
      (_) => TerminalScreen(
        key: ValueKey(found.viewKey),
        server: s,
        pane: found,
        initialScroll: link.scroll,
        initialView: spot != null
            ? PaneView.values.asNameMap()[spot.view]
            : link.scroll == null
            ? null
            : PaneView.terminal,
        initialChatDraft: spot?.chatDraft ?? '',
        initialTermDraft: spot?.termDraft ?? '',
      ),
      title: found.displayName,
      subtitle: found.session,
    );
  }

  Future<void> _takePendingShare() async {
    final id = await pendingShare();
    if (id != null && mounted) await _openLink(AppLink(share: id));
  }

  /// 공유 확장이 넘긴 것 — 받을 칸을 고르면 그 칸의 입력줄에 붙인다. 보내기는 사람이 누른다.
  Future<void> _receiveShare(Server server, String id) async {
    final nav = navigatorKey.currentState;
    // 꺼내면 비므로, 띄울 자리가 있을 때만 꺼낸다.
    if (nav == null) return;
    final drop = await takeSharedDrop(id);
    if (drop == null || drop.isEmpty || !mounted) return;
    final pane = await nav.push<Pane>(
      MaterialPageRoute(fullscreenDialog: true, builder: (_) => ShareTargetScreen(server: server, drop: drop, prefs: _hubPrefs(server.account))),
    );
    if (pane == null || !mounted || server.isClosed || _connection.server != server) return;
    if (TerminalScreen.handShare(nav, pane, drop)) return;
    nav.popUntil((r) => r.isFirst);
    // 붙이는 것은 처음 열 때 한 번뿐이다 — 아이패드는 이 화면을 다시 세울 수 있다.
    SharedDrop? fresh = drop;
    Widget page(BuildContext _) {
      final share = fresh;
      fresh = null;
      return TerminalScreen(key: ValueKey(pane.viewKey), server: server, pane: pane, initialView: PaneView.chat, initialShare: share);
    }
    PadSplit.openOrPush(nav, pane.viewKey, page, title: pane.displayName, subtitle: pane.session);
  }

  OverlayEntry? _approvalBanner;
  String? _approvalShown;

  /// 검증용: 빌드 때 `KASA_OPEN_APPROVAL` 을 주면 켜자마자 그 승인 화면을 연다(시뮬레이터는 알림을 못 누른다).
  static const _openApproval = String.fromEnvironment('KASA_OPEN_APPROVAL');

  void _showApproval(String id) {
    _approvalBanner?.remove();
    _approvalBanner = null;
    final nav = navigatorKey.currentState;
    if (nav == null || _approvalShown == id) return;
    _approvalShown = id;
    unawaited(
      nav
          .push(
            MaterialPageRoute<void>(
              fullscreenDialog: true,
              builder: (_) => ApprovalScreen(center: ApprovalCenter.instance, id: id),
            ),
          )
          .whenComplete(() => _approvalShown = null),
    );
  }

  /// 앱이 앞에 있는 동안 새 요청 — 위쪽 띠 하나. 보고 있는 승인 화면이나 그 칸의 대화(제자리 카드)가 있으면 띄우지 않는다.
  void _announceApproval(Approval a) {
    if (_approvalShown != null || !mounted || ApprovalCenter.instance.shownInPlace(a)) return;
    final overlay = navigatorKey.currentState?.overlay;
    if (overlay == null) return;
    _approvalBanner?.remove();
    late final OverlayEntry entry;
    void dismiss() {
      if (_approvalBanner == entry) _approvalBanner = null;
      if (entry.mounted) entry.remove();
    }

    entry = OverlayEntry(
      builder: (_) => Positioned(
        top: 0,
        left: 0,
        right: 0,
        child: ApprovalBanner(
          center: ApprovalCenter.instance,
          id: a.id,
          onOpen: () => _showApproval(a.id),
          onDismiss: dismiss,
        ),
      ),
    );
    _approvalBanner = entry;
    overlay.insert(entry);
  }

  /// 앱을 보는 동안 새 기기가 로그인하면 — 승인 요청과 같은 위쪽 띠. 누르면 허락할지 묻는다.
  void _announceDevice(RosterDevice device) {
    final nav = navigatorKey.currentState;
    final overlay = nav?.overlay;
    if (nav == null || overlay == null || !mounted) return;
    late final OverlayEntry entry;
    void dismiss() {
      if (entry.mounted) entry.remove();
    }

    entry = OverlayEntry(
      builder: (_) => Positioned(
        top: 0,
        left: 0,
        right: 0,
        child: ListenableBuilder(
          listenable: DeviceJoins.instance,
          builder: (context, _) {
            if (!DeviceJoins.instance.waiting.any((d) => d.id == device.id)) {
              WidgetsBinding.instance.addPostFrameCallback((_) => dismiss());
              return const SizedBox.shrink();
            }
            return TopBanner(
              key: const Key('join-banner'),
              title: '「${device.name}」 기기가 들어오려고 해요',
              detail: '${device.kindName} · 내가 로그인한 기기면 허락해 주세요',
              onOpen: () {
                dismiss();
                unawaited(answerDevice(nav.context, device));
              },
              onDismiss: dismiss,
            );
          },
        ),
      ),
    );
    overlay.insert(entry);
  }

  // An explicit logout record takes precedence over development launch defaults.
  static const _baked = String.fromEnvironment('KASA_ROOT');
  static const _preferBaked = bool.fromEnvironment('KASA_ROOT_REPLACE');

  void _loadTokens(Server server) {
    // 서버가 정해지는 자리가 여기 하나라 푸시 등록도 같이 건다.
    PushBridge.instance.bind(server, _openLink);
    unawaited(PushBridge.reconcile(server));
    server.designTokens().then((t) {
      if (t == null ||
          !mounted ||
          server.isClosed ||
          _connection.server != server) {
        return;
      }
      designTokens.value = t;
    });
  }

  void _changed() {
    if (!mounted) return;
    final server = _connection.server;
    final offlineScope = _connection.offlineServer?.resumeScope;
    if (_offlineScope != offlineScope) {
      final previous = _offlineScope; _offlineScope = offlineScope;
      if (previous != null && readingLastScreen(previous)) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (mounted) navigatorKey.currentState?.popUntil((route) => route.isFirst);
        });
      }
    }
    ApprovalCenter.instance.bind(_connection.account);
    // 허락을 기다리는 폰은 남을 들일 수 없다.
    DeviceJoins.instance.bind(_connection.asked == null ? _connection.account : null);
    _bindSnapshot();
    if (appIconsSupported && _connection.phase != ConnectionPhase.restoring) {
      final account = _connection.account;
      phoneAppIconSync.onUnauthorized = () {
        if (_connection.account == account) unawaited(_connection.logout(revoke: false));
      };
      unawaited(phoneAppIconSync.bind(account));
    }
    if (phoneThemeSync.account != _connection.account) {
      if (_connection.account case final account?) {
        unawaited(
          PushBridge.instance.unbind().then((_) {
            if (mounted && _connection.account == account) {
              return PushBridge.instance.bindAccount(account, _openLink);
            }
          }),
        );
      }
      phoneThemeSync.bind(_connection.account);
      weather.bind(_connection.account);
      unawaited(accountPrefs.bind(_connection.account));
      final account = _connection.account;
      phoneThemeSync.onUnauthorized = () {
        if (_connection.account == account) {
          unawaited(_connection.logout(revoke: false));
        }
      };
    }
    if (_boundServer != server) {
      // 켠 뒤 처음 붙는 기계는 지난번 색을 그대로 두고 새 색을 기다린다 — 비우면 대기 화면이 기본 얼굴로 뒤집힌다.
      if (_boundServer != null) designTokens.value = null;
      _boundServer = server;
      PaintingBinding.instance.imageCache.clear();
      PaintingBinding.instance.imageCache.clearLiveImages();
      PushBridge.instance.unbind();
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && _connection.server == server) {
          final reading = server != null && readingLastScreen(server.resumeScope);
          if (!reading) navigatorKey.currentState?.popUntil((route) => route.isFirst);
          final pending = server == null ? null : _pendingLink;
          if (server != null) _pendingLink = null;
          if (server != null && pending != null) unawaited(_openLink(pending));
          if (pending == null && !reading) _resumeSpot();
        }
      });
      if (server != null) _loadTokens(server);
    }
    if (_connection.phase == ConnectionPhase.signedOut) {
      _pendingLink = null;
    }
    setState(() {});
  }

  /// 계정이 정해지면 그 계정의 지난 허브를 읽고, 로그아웃(만료 포함)하면 메모리·파일을 함께 지운다.
  void _bindSnapshot() {
    if (_connection.phase == ConnectionPhase.signedOut) {
      final previous = _hubScope;
      _hubScope = _hubLoaded = null;
      _hubWait?.cancel();
      if (previous != null) {
        unawaited(_snapshots.forget(previous));
        unawaited(HomeWidgetFeed.instance.clear());
      }
      return;
    }
    final account = _connection.account;
    final scope = account != null ? account.scope : _connection.server?.resumeScope;
    if (scope == null || scope == _hubScope) return;
    _hubScope = scope;
    _hubLoaded = null;
    void loaded() {
      _hubWait?.cancel();
      if (mounted && _hubScope == scope) setState(() => _hubLoaded = scope);
    }
    _hubWait?.cancel();
    _hubWait = Timer(_hubReadWait, loaded);
    unawaited(_snapshots.load(scope).then((_) => loaded()));
  }

  HubPrefs _hubPrefs(AccountSession? account) =>
      HubPrefs(scope: account == null ? '' : account.scope);

  @override
  Widget build(BuildContext context) {
    final server = _connection.server;
    final phase = _connection.phase;
    // 로그인 중(계정이 아직 없음)에는 연결 화면을 남긴다 — 갈아 끼우면 친 아이디가 지워진다.
    if (phase == ConnectionPhase.restoring) {
      return const Scaffold(body: SafeArea(child: TwinsLoading()));
    }
    if (server == null && _connection.account == null) {
      return ConnectScreen(
        onConnected: _connection.connectLegacy,
        onLogin: _connection.login,
        message: _connection.message,
        relay: (origin) => _connection.relay(origin, null),
        installId: _connection.installId,
        onSession: _connection.adopt,
      );
    }
    if (server == null) {
      final scope = _hubScope;
      if (scope != null && _hubLoaded != scope) {
        return const Scaffold(body: SafeArea(child: TwinsLoading()));
      }
      final seen = scope == null ? null : _snapshots.peek(scope);
      final offline = _connection.offlineServer;
      // 본 적이 하나도 없을 때만 대기 화면이다. 한 번이라도 본 허브는 연결 전·끊김에도 그대로 띄운다.
      if (seen == null || seen.isEmpty || offline == null) {
        return MobileTabs(
          key: ValueKey(scope),
          server: null,
          students: AccountWaitingScreen(connection: _connection),
        );
      }
      return MobileTabs(
        key: ValueKey(scope),
        server: null,
        students: HubScreen(
          key: ObjectKey(offline),
          server: offline,
          offline: true,
          connection: _connection,
          onChangeAddress: _connection.logout,
          prefs: _hubPrefs(offline.account),
        ),
      );
    }
    return MobileTabs(
      key: ValueKey(_hubScope),
      server: server,
      students: HubScreen(
        key: ObjectKey(server),
        server: server,
        connection: server.account == null ? null : _connection,
        onChangeAddress: _connection.logout,
        prefs: _hubPrefs(server.account),
      ),
    );
  }
}

/// 본 허브가 하나도 없을 때(처음 로그인)만 쓰는 대기 화면. 한 번이라도 본 뒤로는 허브 안 띠·계정 시트가 같은 일을 한다.
class AccountWaitingScreen extends StatelessWidget {
  const AccountWaitingScreen({super.key, required this.connection});
  final ConnectionController connection;

  @override
  Widget build(BuildContext context) => TwinBackdrop(
    child: Scaffold(
      backgroundColor: Colors.transparent,
      appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('기기 연결')),
      body: SafeArea(
        child: ListView(
          padding: const EdgeInsets.all(24),
          children: [
            ListenableBuilder(
              listenable: connection,
              builder: (_, _) => Center(
                child: TwinsMark(hopping: connection.phase == ConnectionPhase.checking, face: Look.pullFace),
              ),
            ),
            const SizedBox(height: Look.fieldGap),
            ListenableBuilder(
              listenable: connection,
              builder: (_, _) => connection.asked == null
                  ? AccountStatus(connection: connection)
                  : ApprovalWaitingBody(connection: connection),
            ),
          ],
        ),
      ),
    ),
  );
}

/// 아이폰 앱바의 뒤로·닫기 그림 — 옅은 동그라미 안의 iOS 아이콘.
class _AppleBarGlyph extends StatelessWidget {
  const _AppleBarGlyph(this.icon);

  final IconData icon;

  @override
  Widget build(BuildContext context) => GlassDisc(child: Icon(icon, size: 19));
}
