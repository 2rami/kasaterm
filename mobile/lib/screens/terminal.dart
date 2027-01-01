import 'dart:async';
import 'dart:math' as math;
import '../background_grace.dart';
import '../device_wash.dart';
import '../device_shape.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:image_picker/image_picker.dart' show XFile;

import '../claude_style.dart';
import '../conversation.dart';
import '../my_prompts.dart';
import '../copy_notice.dart';
import '../grid_canvas.dart';
import '../file_link.dart';
import '../grid_select.dart';
import '../hardware_keys.dart';
import '../key_bar_prefs.dart';
import '../live_input.dart';
import '../resume_spot.dart';
import '../room_faces.dart';
import '../weather/store.dart';
import '../push.dart';
import '../apple_look.dart';
import 'pad_split.dart';
import '../attachments.dart';
import '../image_attachment.dart';
import '../photo_attachment_button.dart';
import '../hub_model.dart';
import '../look.dart';
import '../server.dart';
import '../mark_motion.dart';
import '../pane_signal.dart';
import '../status_face.dart';
import '../status_style.dart';
import '../student_art.dart';
import '../term_session.dart';
import '../theme_prefs.dart';
import '../weather/card.dart';
import '../weather/scene.dart';
import 'conversation_view.dart';
import 'palette.dart';
import 'pane_actions.dart';
import 'pane_info_sheet.dart';
import 'photo_editor.dart';
import 'settings_terminal.dart';
import 'share_page.dart';
import 'shell_blocks_view.dart';
import 'controls.dart';
import '../glyphs.dart';

/// 학생 하나의 화면. 위는 격자(또는 그림), 아래는 키 줄과 답장 입력창.
class TerminalScreen extends StatelessWidget {
  const TerminalScreen({
    super.key,
    required this.server,
    required this.pane,
    this.initialScroll,
    this.session,
    this.pickImage,
    this.editImage = editAttachmentImage,
    this.pickFiles,
    this.initialShare,
    this.initialView,
    this.initialChatDraft = '',
    this.initialTermDraft = '',
  });

  final Server server;
  final Pane pane;

  /// 앱이 거둬졌다 다시 켜졌을 때 이어 쓰는 글(`resume_spot.dart`). 터미널 쪽 글이 있으면 적어 두기로 연다 —
  /// 바로 치기였으면 그 글은 이미 화면 입력상자에 있어 남기지 않는다.
  final String initialChatDraft;
  final String initialTermDraft;

  /// 열 때의 쪽. 없으면 둘째 쪽(대화·명령 묶음)이 먼저다 — 지난번에 고른 쪽을 이어받지 않는다
  /// (2026-10-07 「대화를 기본으로 하고 x 옆에 터미널 아이콘으로 터미널 보기」).
  final PaneView? initialView;

  /// 검증용 — 열자마자 위로 이만큼(px) 넘긴 상태로.
  final double? initialScroll;
  @visibleForTesting
  final TermSession? session;
  @visibleForTesting
  final Future<Uint8List?> Function()? pickImage;
  @visibleForTesting
  final Future<Uint8List?> Function(BuildContext, Uint8List)? editImage;
  @visibleForTesting
  final Future<List<LocalFile>> Function()? pickFiles;

  /// 다른 앱의 공유로 이 학생을 골라 열었을 때 — 열자마자 입력줄에 붙인다(docs/phone-attachments.md).
  final SharedDrop? initialShare;

  /// 이미 열려 있는 [pane] 의 화면에 [drop] 을 붙이고 그 화면으로 돌아간다. 새로 열면 그 화면에 쓰던 글이 사라진다.
  /// 열린 화면이 없으면 `false`.
  static bool handShare(NavigatorState root, Pane pane, SharedDrop drop) {
    final open = _TerminalScreenState._screens.where((s) => s.mounted && s._pane.viewKey == pane.viewKey).lastOrNull;
    if (open == null) return false;
    final route = ModalRoute.of(open.context);
    // 아이패드의 오른쪽 판은 제 길잡이를 따로 쓴다 — 위에 덮인 것만 걷으면 보인다.
    root.popUntil((r) => r.isFirst || r == route);
    open._choose(PaneView.chat);
    unawaited(open._takeShare(drop));
    return true;
  }

  /// 맨 앞에 떠 있는 칸(`Pane.viewKey`).
  static String? get front => _TerminalScreenState._screens
      .where((s) => s.mounted && (ModalRoute.of(s.context)?.isCurrent ?? false))
      .lastOrNull
      ?._pane
      .viewKey;

  @visibleForTesting
  static void forgetDrafts() => _TerminalScreenState._left.clear();

  @override
  Widget build(BuildContext context) => DeviceWash.ofPane(route: pane.machine, child: _Terminal(this));
}

class _Terminal extends StatefulWidget {
  const _Terminal(this.screen);

  final TerminalScreen screen;

  @override
  State<_Terminal> createState() => _TerminalScreenState();
}

class _TerminalScreenState extends State<_Terminal> {
  /// 지금 떠 있는 화면들 — 공유가 이미 연 칸을 찾는다.
  static final _screens = <_TerminalScreenState>[];

  /// 보내지 않고 떠난 대화 글(칸 → 글). 얼굴을 눌러 옆 칸에 다녀와도 쓰던 글이 남는다.
  static final _left = <String, String>{};

  List<Pane> get _mates => RoomHost.current?.roomMates(widget.screen.pane.viewKey) ?? const [];

  late final TermSession _session =
      widget.screen.session ?? TermSession(widget.screen.server, widget.screen.pane);
  final _input = TextEditingController();
  final _inputFocus = FocusNode();

  /// 대화 보기의 입력줄은 따로 — 바로 치기 칸의 글은 이미 화면 입력상자에 가 있어 같은 칸을 쓰면
  /// 대화에서 보낼 때 두 번 들어간다. 두 칸 다 살려 두니 쪽을 바꿔도 쓰던 글이 남는다.
  final _chatInput = TextEditingController();
  final _chatFocus = FocusNode();
  bool _ctrl = false;
  bool _sending = false;
  bool _attaching = false;

  /// 입력상자에 붙여 두고 아직 안 보낸 사진. 대화 보기는 상자를 안 보여 주니 입력줄 위에 띄운다.
  final List<Uint8List> _pendingPhotos = [];

  /// 상자에 경로로 넣어 둔 파일 — 그 기계에 둔 절대 경로.
  final List<({String name, String path})> _pendingFiles = [];
  bool get _pendingAttachment => _pendingPhotos.isNotEmpty || _pendingFiles.isNotEmpty;

  void _clearPending() {
    _pendingPhotos.clear();
    _pendingFiles.clear();
  }

  /// 대화 보기의 기록 — 보낸 말을 기록보다 먼저 세우려고 화면이 쥔다.
  final _conversation = Conversation();

  /// Info 시트의 「내 프롬프트」가 대화 보기를 그 말 자리로 옮기는 손잡이.
  final _jump = ConversationJump();

  /// 지금의 pane — 열 때 받은 것으로 시작해 목록을 다시 받아 갈아 끼운다. 셸에서
  /// claude 를 띄우면 이름·얼굴·상태가 따라오고, 사진 버튼도 그때 켜진다(2026-09-17
  /// 지적 「머리글은 셸인데 버튼은 되는데?」·「학생 이미지 안 보여」).
  late Pane _pane = widget.screen.pane;
  Timer? _paneTimer;
  bool _paneRefreshing = false;
  (String, String?, int?)? _readView;
  bool _markingView = false;


  /// 바로 치기(기본) — 확정된 글자가 곧바로 화면의 입력상자에 붙는다. 끄면 아래
  /// 칸에 적어 두었다 한 번에 보낸다(긴 글을 다듬을 때).
  late bool _live = widget.screen.initialTermDraft.isEmpty;
  final _liveInput = LiveInput();
  String _composing = '';
  DateTime _lastLiveSend = DateTime.fromMillisecondsSinceEpoch(0);

  /// 입력칸을 프로그램이 비우는 동안 — 그 변화를 지우기로 보내지 않게.
  bool _resetting = false;

  /// 터미널 쪽 글자 고르기 — 마크다운 글처럼 길게 눌러 고르고 손잡이로 넓힌다. 초점은 잡지 않는다:
  /// 잡으면 터미널을 누를 때마다 입력칸이 초점을 잃어 자판이 내려간다. 대신 치기·쪽 넘김에 고름을 걷는다.
  final _selection = GlobalKey<SelectionAreaState>();
  final _selectionFocus = FocusNode(canRequestFocus: false, skipTraversal: true);

  /// 대화 쪽 글 고르기 — 터미널 쪽과 같은 손맛·같은 까닭으로 초점을 잡지 않는다.
  final _chatSelection = GlobalKey<SelectionAreaState>();
  final _chatSelectionFocus = FocusNode(canRequestFocus: false, skipTraversal: true);

  /// 고른 글이 화면 어디에 있나. 초점을 안 잡으니 고른 글 바깥을 눌러도 초점을 잃지 않아 고름이 안 풀린다 —
  /// 바깥 탭은 [_onPagePointerUp] 이 걷는다. 고른 글 위를 누른 것(iOS 는 메뉴를 여닫는다)은 빼야 하는데 영역
  /// 자신의 고름 기하는 감춰져 있어, 영역 바로 안에 같은 종류의 담는 칸을 하나 더 두고 그 기하를 읽는다.
  final _termGeometry = StaticSelectionContainerDelegate();
  final _chatGeometry = StaticSelectionContainerDelegate();
  final _termGeometryBox = GlobalKey();
  final _chatGeometryBox = GlobalKey();

  /// 지금 손가락이 탭이 될 수 있나 — 하나만 닿았고, 문턱만큼 안 움직였고, 길게 누르기 전에 뗐다.
  int? _tapPointer;
  Offset _tapAt = Offset.zero;
  int _pointers = 0;
  Timer? _tapHeld;

  /// 답장·키를 보낼 때마다 올린다 — 화면이 맨 아래로 내려간다.
  int _bottomTick = 0;

  void _toBottom() {
    _dropSelection();
    setState(() => _bottomTick++);
  }

  void _dropSelection() {
    _selection.currentState?.selectableRegion.clearSelection();
    _chatSelection.currentState?.selectableRegion.clearSelection();
  }

  void _focusMoved() {
    if (_inputFocus.hasFocus || _chatFocus.hasFocus) _dropSelection();
  }

  /// 고르기 영역 안쪽 — 고른 글 기하를 읽는 담는 칸과 손가락 엿보기. 엿보기만 하고 겨루지 않는다(밀기·스크롤·
  /// 길게 눌러 고르기를 빼앗지 않게). 고름 손잡이와 메뉴는 위층(Overlay)에 떠서 여기로 오지 않는다.
  Widget _selectable(StaticSelectionContainerDelegate geometry, GlobalKey box, Widget child) => SelectionContainer(
    delegate: geometry,
    child: Listener(
      key: box,
      onPointerDown: _onPagePointerDown,
      onPointerMove: _onPagePointerMove,
      onPointerUp: _onPagePointerUp,
      onPointerCancel: _onPagePointerCancel,
      child: child,
    ),
  );

  void _onPagePointerDown(PointerDownEvent e) {
    _pointers++;
    _tapHeld?.cancel();
    if (_pointers > 1) {
      _tapPointer = null;
      return;
    }
    _tapPointer = e.pointer;
    _tapAt = e.position;
    _tapHeld = Timer(kLongPressTimeout, () => _tapPointer = null);
  }

  void _onPagePointerMove(PointerMoveEvent e) {
    if (e.pointer == _tapPointer && (e.position - _tapAt).distance > kTouchSlop) _tapPointer = null;
  }

  void _onPagePointerUp(PointerUpEvent e) {
    _pointers = math.max(0, _pointers - 1);
    final tap = e.pointer == _tapPointer;
    _tapPointer = null;
    _tapHeld?.cancel();
    // 누른 것도 폰을 쓰는 것이다 — 데스크톱에 내줬던 원본 크기를 되찾는다(터미널 보기가 쥐는 동안만 보낸다).
    if (tap) _session.touch();
    if (tap && !_onSelection(e.position)) _dropSelection();
  }

  void _onPagePointerCancel(PointerCancelEvent e) {
    _pointers = math.max(0, _pointers - 1);
    if (e.pointer == _tapPointer) _tapPointer = null;
  }

  /// 대화 쪽 고르기 메뉴 — 고른 글이 말풍선 하나 안이면 「말풍선 복사」를 더한다. 길게 누르기가 고르기 몫이라
  /// 말풍선 통째 복사는 여기서 고른다.
  Widget _chatSelectionMenu(BuildContext context, SelectableRegionState region) {
    final box = _chatGeometryBox.currentContext?.findRenderObject();
    final bubble = box is RenderBox && box.attached ? selectedBubbleText(box, _chatGeometry.value) : null;
    return gridSelectionMenu(context, region, extra: [
      if (bubble != null)
        ContextMenuButtonItem(
          label: '말풍선 복사',
          onPressed: () {
            unawaited(copyAndTell(context, bubble));
            region.hideToolbar();
            region.clearSelection();
          },
        ),
    ]);
  }

  bool _onSelection(Offset global) {
    for (final (geometry, key) in [(_termGeometry, _termGeometryBox), (_chatGeometry, _chatGeometryBox)]) {
      final box = key.currentContext?.findRenderObject();
      if (box is! RenderBox || !box.attached || !geometry.value.hasSelection) continue;
      final toScreen = box.getTransformTo(null);
      if (geometry.value.selectionRects.any((r) => MatrixUtils.transformRect(toScreen, r).contains(global))) {
        return true;
      }
    }
    return false;
  }

  /// 지금 보는 쪽 — 화면마다 따로다(아이패드 여러 열이 서로의 쪽을 끌고 가지 않게).
  late final _facing = ValueNotifier<PaneView>(
    widget.screen.initialView ?? PaneView.chat,
  );

  /// 터미널(0) ↔ 대화(1) 두 쪽. 손가락은 PageView 가 아니라 [_ViewSwipe] 가 받는다 —
  /// 기본 밀기엔 각도·시작 자리 판정이 없어 비스듬히 읽어 내리다 쪽이 넘어간다.
  late final PageController _pages = PageController(initialPage: _shownPage);
  Drag? _drag;

  /// 쪽 사이에 걸쳐 있는 동안 — 두 쪽 다 깨어 있어야 밀려 들어오는 쪽이 멈춰 보이지 않는다.
  bool _paging = false;
  late bool _lastSecond = _hasSecond(_pane);

  int get _shownPage =>
      _hasSecond(_pane) && _facing.value == PaneView.chat ? 1 : 0;

  /// 뒤로 가는 순간 보던 자리를 적어 둔다 — 그 사이 iOS 가 앱을 거두면 다시 켤 때 여기로 돌아온다.
  late final AppLifecycleListener _lifecycle;

  /// 찾기 판 「이 칸」 묶음에 내놓은 동작을 거두는 손잡이.
  late final VoidCallback _withdrawCommands;

  Orientation? _orientation;
  Timer? _rotateCheck;

  void _keepSpot() {
    if (widget.screen.server.isClosed) return;
    unawaited(const ResumeSpotStore().save(ResumeSpot(
      scope: widget.screen.server.resumeScope,
      pane: _pane.id,
      machine: _pane.machine,
      view: _facing.value.name,
      chatDraft: _chatInput.text,
      termDraft: _live ? '' : _input.text,
      at: DateTime.now(),
    )));
  }

  @override
  void initState() {
    super.initState();
    final left = _left.remove(widget.screen.pane.viewKey);
    _chatInput.text = widget.screen.initialChatDraft.isNotEmpty ? widget.screen.initialChatDraft : left ?? '';
    _input.text = widget.screen.initialTermDraft;
    _lifecycle = AppLifecycleListener(onHide: _keepSpot, onResume: () {
      _readView = null;
      unawaited(_refreshPane());
    });
    _screens.add(this);
    _facing.addListener(_followView);
    BackgroundGrace.instance.addListener(_graceChanged);
    _inputFocus.onKeyEvent = _onHardwareKey;
    _inputFocus.addListener(_focusMoved);
    _chatFocus.addListener(_focusMoved);
    _session.connect();
    _startPaneRefresh();
    unawaited(keyBarLayout.ensureLoaded());
    _withdrawCommands = offerPaneCommands(widget.screen.pane.viewKey, _paneCommands);
    if (widget.screen.initialShare case final drop?) {
      WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(_takeShare(drop)));
    }
    WidgetsBinding.instance.addPostFrameCallback((_) => unawaited(_readPane(_pane)));
  }

  Future<void> _readPane(Pane pane) async {
    if (!mounted || _markingView || pane.closed || pane.mirrorOf != null) return;
    final lifecycle = WidgetsBinding.instance.lifecycleState;
    if ((lifecycle != null && lifecycle != AppLifecycleState.resumed) ||
        ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    final view = (pane.viewKey, pane.agentSessionId, pane.notificationId);
    if (view == _readView) return;
    _markingView = true;
    try {
      final ids = await widget.screen.server.markPaneRead(pane);
      await PushBridge.withdraw(pane.machine, ids);
      _readView = view;
    } on ServerException {
      // The next pane poll retries a view that the origin did not acknowledge.
    } finally {
      _markingView = false;
    }
  }

  void _startPaneRefresh() {
    _paneTimer ??= Timer.periodic(HubModel.pollEvery, (_) => _refreshPane());
  }

  void _stopPaneRefresh() {
    _paneTimer?.cancel();
    _paneTimer = null;
  }

  /// 허브와 같은 박자로 이 pane 한 줄만 다시 받는다. 실패는 조용히 — 다음 바퀴가 있다.
  Future<void> _refreshPane() async {
    if (_paneRefreshing || !mounted) return;
    _paneRefreshing = true;
    try {
      final panes = await widget.screen.server.panes(machine: widget.screen.pane.machine);
      final found = panes.where((p) => p.id == widget.screen.pane.id).firstOrNull;
      if (found == null || !mounted ||
          (widget.screen.pane.surfaceKey != null && found.surfaceKey != widget.screen.pane.surfaceKey)) {
        return;
      }
      unawaited(_readPane(found));
      if (!_samePane(found, _pane)) setState(() => _pane = found);
    } catch (_) {
      // 목록 한 번 못 받은 것 — 화면은 열 때 정보로 계속 그린다.
    } finally {
      _paneRefreshing = false;
    }
  }

  static bool _samePane(Pane a, Pane b) =>
      a.name == b.name &&
      a.userName == b.userName &&
      a.slug == b.slug &&
      a.status == b.status &&
      a.kind == b.kind &&
      a.idleSecs == b.idleSecs &&
      a.doneUntilMs == b.doneUntilMs && a.reportedFailure == b.reportedFailure && a.error == b.error && a.bgActive == b.bgActive &&
      a.hasRunningSubagents == b.hasRunningSubagents &&
      a.doing == b.doing &&
      a.compactPct == b.compactPct &&
      a.session == b.session &&
      a.harness == b.harness &&
      a.cwd == b.cwd &&
      a.branch == b.branch &&
      a.mirrorOf == b.mirrorOf &&
      a.contextPct == b.contextPct &&
      a.closed == b.closed;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final now = MediaQuery.orientationOf(context);
    final turned = _orientation != null && _orientation != now;
    _orientation = now;
    if (!turned) return;
    _rotateCheck?.cancel();
    _rotateCheck = Timer(Look.rotateSettle, _reshowKeyboard);
  }

  /// 자판을 띄운 채 폰을 돌리면 iOS 엔진이 자판 높이를 0 으로 내렸다가 다음 자판 알림에 되찾는데(시뮬레이터 약
  /// 0.7초), 실기 가로에선 되찾지 못하고 0 에 남았다(flutter/engine#37719 가 남긴 틈) — 화면이 자판 뒤까지 깔려
  /// 입력줄·키 줄이 가린다. 돌리고 [Look.rotateSettle] 뒤에도 0 이면 입력칸 초점을 놓았다 다시 잡아 새 높이를 받는다.
  /// 쓰던 글은 칸에 남는다.
  void _reshowKeyboard() {
    if (!mounted) return;
    final media = MediaQuery.of(context);
    final field = _inputFocus.hasFocus ? _inputFocus : (_chatFocus.hasFocus ? _chatFocus : null);
    if (field == null || !keyboardLostOnTurn(screen: media.size, focused: true, inset: media.viewInsets.bottom)) {
      return;
    }
    // 입력 연결을 닫았다 다시 여는 정식 길로 — 채널에 hide·show 를 바로 보내면 iOS 자판이 다시 안 올라온다.
    field.unfocus();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) field.requestFocus();
    });
  }

  /// 찾기 판 맨 앞 「이 칸」 묶음 — 이 화면에만 있는 동작. 닫기·옆에 추가 같은 칸 메뉴 동작은 허브가 붙인다.
  List<PaletteItem> _paneCommands() {
    if (!mounted) return const [];
    final pane = _pane;
    final second = _hasSecond(pane);
    final chat = second && _facing.value == PaneView.chat;
    final blocks = _canBlocks(pane);
    return [
      if (second)
        PaletteItem(
          group: PaletteGroup.pane,
          title: chat ? '터미널로 보기' : blocks ? '명령으로 보기' : '대화로 보기',
          icon: chat ? Glyphs.terminal : blocks ? Glyphs.view_agenda_outlined : Glyphs.forum_outlined,
          keywords: '보기 바꾸기 터미널 대화 명령',
          run: () => _choose(chat ? PaneView.terminal : PaneView.chat),
        ),
      if (chat && _canChat(pane))
        PaletteItem(
          group: PaletteGroup.pane,
          title: '칸 정보',
          icon: Glyphs.info_outline,
          keywords: '지금 내 프롬프트',
          run: () => _showInfo(_pane),
        ),
      if (!chat)
        PaletteItem(
          group: PaletteGroup.pane,
          title: _live ? '적어 두고 한 번에 보내기' : '바로 치기',
          icon: _live ? Glyphs.edit_note : Glyphs.keyboard_alt_outlined,
          keywords: '입력 방식',
          run: _toggleLive,
        ),
      PaletteItem(
        group: PaletteGroup.pane,
        title: '키 줄 바꾸기',
        icon: Glyphs.tune,
        keywords: '키 단추 순서 숨기기 설정 터미널',
        run: () => openTerminalSettings(context),
      ),
    ];
  }

  @override
  void dispose() {
    _screens.remove(this);
    if (_chatInput.text.trim().isNotEmpty) _left[widget.screen.pane.viewKey] = _chatInput.text;
    _withdrawCommands();
    _rotateCheck?.cancel();
    _lifecycle.dispose();
    // 닫고 나간 화면으로 다시 끌려오지 않게.
    unawaited(const ResumeSpotStore().clear());
    _stopPaneRefresh();
    _facing
      ..removeListener(_followView)
      ..dispose();
    BackgroundGrace.instance.removeListener(_graceChanged);
    _session.dispose();
    _input.dispose();
    _inputFocus.dispose();
    _chatInput.dispose();
    _chatFocus.dispose();
    _selectionFocus.dispose();
    _chatSelectionFocus.dispose();
    _termGeometry.dispose();
    _chatGeometry.dispose();
    _tapHeld?.cancel();
    _pages.dispose();
    super.dispose();
  }

  /// 화면·초안은 남기고 연결만 새로 맺어, 유예 안에서 죽은 소켓도 기다리지 않는다.
  void _graceChanged() {
    if (BackgroundGrace.instance.live) {
      _session.resume();
      _startPaneRefresh();
      unawaited(_refreshPane());
    } else {
      _session.pause();
      _stopPaneRefresh();
    }
  }

  /// 보낼 때 입력창의 글 전체만 읽는다 — 조합 중인 자모가 새어 나갈 길이 없다.
  Future<void> _send(TextEditingController field, FocusNode focus) async {
    final text = field.text;
    if (_sending || _attaching || (text.isEmpty && !_pendingAttachment)) return;
    _dropSelection();
    // 보낸 말은 누른 순간 말풍선으로 — 기록 파일을 거쳐 돌아오기를 기다리면 몇 초 빈다.
    final echo = field == _chatInput && _canChat(_pane)
        ? _conversation.echo(text, photos: List.of(_pendingPhotos))
        : null;
    setState(() {
      _sending = true;
      _bottomTick++;
    });
    try {
      if ((_pendingAttachment || (_ctrl && field == _input)) && !_session.canSend) {
        throw const ServerException('다시 연결 중이에요. 글과 사진은 그대로 두었어요.');
      }
      if (text.isEmpty && _pendingAttachment) {
        _session.sendText('\r');
      } else if (_ctrl && text.length == 1 && field == _input) {
        _session.ctrl(text);
      } else if (_pendingAttachment) {
        await _session.replyAfterAttachment(text);
      } else {
        await _session.reply(text, chat: field == _chatInput);
      }
      if (!mounted || widget.screen.server.isClosed) return;
      field.clear();
      _ctrl = false;
      _clearPending();
    } on ServerException catch (e) {
      if (echo != null) _conversation.withdraw(echo);
      if (mounted) _toast(e.message);
    } finally {
      if (mounted) {
        setState(() => _sending = false);
        focus.requestFocus();
      }
    }
  }

  /// 추천 칩·카드 명령 — 입력칸을 그 글로 채우고 자판을 올린다. 보내기는 사람이 한다.
  void _draftCommand(String command) {
    _chatInput.value = TextEditingValue(
      text: command,
      selection: TextSelection.collapsed(offset: command.length),
    );
    _chatFocus.requestFocus();
  }

  /// 명령 묶음의 폴더 고리·다시 실행·시작 칩 — 입력칸에 쓰던 글은 그대로 두고 그 명령만 보낸다.
  Future<void> _runCommand(String command) async {
    if (_sending) return;
    setState(() {
      _sending = true;
      _bottomTick++;
    });
    try {
      await _session.reply(command, chat: true);
    } on ServerException catch (e) {
      if (mounted) _toast(e.message);
    } finally {
      if (mounted) setState(() => _sending = false);
    }
  }

  void _sendLive(List<int> bytes) {
    if (bytes.isEmpty) return;
    _dropSelection();
    _session.sendBytes(bytes);
    _lastLiveSend = DateTime.now();
    _bottomTick++;
  }

  /// 하드웨어 키보드(아이패드) — 입력칸이 못 받는 키를 pane 으로. 터미널 입력칸에만 단다 —
  /// 대화 보기의 입력칸은 말풍선을 쓰는 칸이라 넘기지 않는다.
  KeyEventResult _onHardwareKey(FocusNode _, KeyEvent e) {
    final s = _session;
    if (e is KeyUpEvent || !s.canSend || _attaching) return KeyEventResult.ignored;
    final keys = HardwareKeyboard.instance;
    // Shift+Enter — 소프트 키 ⇧↵ 와 같은 줄바꿈. 칸의 글을 먼저 보내고 잇는다.
    if (_live &&
        keys.isShiftPressed &&
        (e.logicalKey == LogicalKeyboardKey.enter ||
            e.logicalKey == LogicalKeyboardKey.numpadEnter)) {
      _liveSubmit('\n');
      return KeyEventResult.handled;
    }
    final k = hardwareKey(
      e.logicalKey,
      e.physicalKey,
      ctrl: keys.isControlPressed,
      shift: keys.isShiftPressed,
      alt: keys.isAltPressed,
      meta: keys.isMetaPressed,
      fieldEmpty: _input.text.isEmpty,
      appCursor: s.grid.appCursor,
    );
    if (k == null) return KeyEventResult.ignored;
    // 적어 두는 칸의 글은 pane 에 아직 없다 — pane 이 비워도 그대로 둔다.
    if (_live && k.resetField) setState(_dropLive);
    s.sendBytes(k.bytes);
    _toBottom();
    return KeyEventResult.handled;
  }

  /// 입력칸을 비운다 — 이미 pane 에 간 글을 지우기로 보내지 않고.
  void _dropLive() {
    _resetting = true;
    _liveInput.reset();
    _input.clear();
    _resetting = false;
    _composing = '';
  }

  void _onLiveChanged(String _) {
    if (_resetting) return;
    _sendLive(_liveInput.update(_input.value));
    setState(() => _composing = _liveInput.composing);
  }

  /// 엔터 — 글자 바로 뒤에 붙여 보내면 Ink 가 엔터를 먹는다(서버 `send` 가 140ms 를
  /// 기다리는 이유와 같다). 마지막 글자에서 조금 떨어뜨려 보낸다. [enter] 가 LF 면 줄바꿈.
  Future<void> _liveSubmit([String enter = '\r']) async {
    if (_sending || _attaching || !_session.canSend) return;
    _sendLive(_liveInput.flush(_input.value));
    setState(_dropLive);
    final gap = DateTime.now().difference(_lastLiveSend);
    try {
      await _session.sendTextAfter(enter, TermSession.enterGap - gap);
    } on ServerException catch (e) {
      if (mounted) _toast(e.message);
      return;
    }
    if (!mounted || widget.screen.server.isClosed) return;
    if (enter == '\r') _clearPending();
    _toBottom();
    _inputFocus.requestFocus();
  }

  void _toggleLive() {
    setState(() {
      _live = !_live;
      _dropLive();
    });
    _inputFocus.requestFocus();
  }

  void _toast(String text) {
    ScaffoldMessenger.of(context)
      ..hideCurrentSnackBar()
      ..showSnackBar(SnackBar(content: Text(text)));
  }

  String _stateText(TermSession s) => switch (s.state) {
    TermState.connecting => '연결 중…',
    // 웹 셸은 서버가 id 로 붙는 모든 연결을 미러로 보지만 데스크톱에 원본 화면이 없다.
    TermState.connected =>
      s.mirror && !_pane.isWebShell ? '데스크톱 화면 그대로' : '웹 셸',
    TermState.reconnecting => '다시 연결 중…',
    TermState.gone => '끝난 화면',
  };

  /// 데스크톱의 × 와 같다 — 허브 판과 같은 닫기 길(일 없는 셸은 묻지 않고, 닫은 뒤 되돌리기). 닫히면 허브로 돌아간다.
  /// 확인창의 칸 줄을 눌러도 이 화면이 이미 그 칸이라 새로 띄우지 않는다.
  Future<void> _closePane(Pane pane) async {
    final closed = await closePaneFlow(context, server: widget.screen.server, pane: pane, onOpen: (_) {});
    if (closed && mounted) Navigator.of(context).pop();
  }

  /// 대화 기록이 있는 창인가 — 셸·웹 셸엔 학생이 없어 격자만 있다.
  static bool _canChat(Pane p) => !p.isShell && !p.isWebShell;

  /// 셸 칸 — 둘째 쪽이 명령 묶음(`ShellBlocksView`)이다. 창 밖 셸(`web-`)도 같다(워프처럼 치고 결과를 카드로).
  static bool _canBlocks(Pane p) => p.isShell;

  /// 터미널 옆에 둘째 쪽(대화·명령 묶음)이 있나.
  static bool _hasSecond(Pane p) => _canChat(p) || _canBlocks(p);

  void _showTerminal() => _choose(PaneView.terminal);

  void _showInfo(Pane pane) => unawaited(showPaneInfoSheet(
        context,
        server: widget.screen.server,
        pane: pane,
        prompts: () => myPrompts(groupRows(_conversation.items)),
        jump: _jump,
        onTerminal: _showTerminal,
      ));

  /// 닫기 옆 단추·「터미널로 보기」 — 쪽은 [_followView] 가 옮긴다.
  void _choose(PaneView v) => _facing.value = v;

  /// 쪽을 [_facing] 에 맞춘다. 밀어서 바뀐 것이면 이미 그 쪽이라 그대로 둔다. 입력칸에 초점이
  /// 있었으면 새 쪽 입력칸으로 옮긴다 — 두 칸 다 살아 있어 자판이 내려갔다 올라오지 않는다.
  void _followView() {
    if (!mounted) return;
    _dropSelection();
    final want = _shownPage;
    if (_inputFocus.hasFocus || _chatFocus.hasFocus) {
      (want == 1 ? _chatFocus : _inputFocus).requestFocus();
    }
    if (!_pages.hasClients || _drag != null) return;
    if ((_pages.page ?? want.toDouble()).round() == want) return;
    if (Look.still(context)) {
      _pages.jumpToPage(want);
    } else {
      _pages.animateToPage(
        want,
        duration: Look.viewFlip,
        curve: Curves.easeOutCubic,
      );
    }
  }

  /// 밀기를 받을 자리인가. 뒤로 가기 띠에서 시작한 손가락은 뒤로 가기 몫이다.
  bool _swipeStarts(Offset at) {
    if (!_hasSecond(_pane) || !_pages.hasClients) return false;
    final edge = math.max(MediaQuery.paddingOf(context).left, Look.backEdge);
    return at.dx >= edge;
  }

  Map<Type, GestureRecognizerFactory> get _swipeGestures => {
    _ViewSwipe: GestureRecognizerFactoryWithHandlers<_ViewSwipe>(
      () => _ViewSwipe(debugOwner: this),
      (r) => r
        ..starts = _swipeStarts
        ..onStart = _swipeStart
        ..onUpdate = (d) {
          _drag?.update(d);
        }
        ..onEnd = _swipeEnd
        ..onCancel = () {
          _drag?.cancel();
        },
    ),
  };

  void _swipeStart(DragStartDetails d) =>
      _drag = _pages.position.drag(d, () => _drag = null);

  /// 놓으면 가까운 쪽으로 미끄러진다. 동작 줄이기면 미끄러지지 않고 그 자리에서 바로 —
  /// 판정은 PageScrollPhysics 와 같다(튕긴 쪽으로 반 쪽 더 간 셈 치고 반올림).
  void _swipeEnd(DragEndDetails d) {
    if (!Look.still(context)) {
      _drag?.end(d);
      return;
    }
    final v = -(d.primaryVelocity ?? 0);
    final page = (_pages.page ?? 0) + (v == 0 ? 0 : v.sign * 0.5);
    _pages.jumpToPage(page.round().clamp(0, _hasSecond(_pane) ? 1 : 0));
  }

  /// 쪽이 반을 넘으면 그 쪽이 지금 보기다 — 입력줄·앱바 단추가 따라온다.
  bool _onPageScroll(ScrollNotification n) {
    if (n.depth != 0 || n.metrics.axis != Axis.horizontal) return false;
    _afterLayout(() {
      switch (n) {
        case ScrollStartNotification():
          _dropSelection();
          if (!_paging) setState(() => _paging = true);
        case ScrollUpdateNotification():
          // 학생이 나가 대화 쪽이 사라지며 되돌아가는 것은 고른 보기를 바꾸지 않는다.
          if (!_hasSecond(_pane) || !_pages.hasClients) return;
          final v = (_pages.page ?? 0).round() >= 1
              ? PaneView.chat
              : PaneView.terminal;
          if (_facing.value != v) _facing.value = v;
        case ScrollEndNotification():
          if (_paging) setState(() => _paging = false);
        default:
      }
    });
    return false;
  }

  /// 쪽 알림은 배치 중에도 온다(쪽 수가 줄어 되돌아갈 때). 그때 화면을 다시 세우면 안 되니 프레임 뒤로.
  void _afterLayout(VoidCallback fn) {
    if (SchedulerBinding.instance.schedulerPhase ==
        SchedulerPhase.persistentCallbacks) {
      SchedulerBinding.instance.addPostFrameCallback((_) {
        if (mounted) fn();
      });
    } else {
      fn();
    }
  }

  /// 떠 있는 대화 입력줄의 높이.
  double _chatFoot = 0;

  Widget _page(int index, int shown, Widget child) => _KeepPage(
    child: TickerMode(enabled: _paging || index == shown, child: child),
  );

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_session, _facing, RoomHost.current?.roomChanges, widget.screen.server.share]),
    builder: (context, _) {
      final theme = Theme.of(context);
      final scheme = theme.colorScheme;
      final s = _session;
      final pane = _pane;
      final accent = studentAccent(context, pane, s.tokens);
      final canChat = _canChat(pane);
      final blocks = _canBlocks(pane);
      final second = canChat || blocks;
      final chat = second && _facing.value == PaneView.chat;
      // 터미널 보기가 떠 있는 동안 원본 격자를 폰 크기로 쥔다(TermSession.holdViewport) — 데스크톱 폭 TUI 를 접으면 깨진다.
      // 명령 묶음은 원본 크기 없이 그리지만, 전체 화면 프로그램(vim·htop)이 도는 동안은 원본 격자를 보이므로 그때도 쥔다.
      final hold = !chat || (blocks && s.grid.alt);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) s.holdViewport = hold;
      });
      if (second != _lastSecond) {
        _lastSecond = second;
        WidgetsBinding.instance.addPostFrameCallback((_) => _followView());
      }
      // 자판이 뜨면 머리를 앱바 한 줄로 접는다 — 글 보이는 높이가 307pt(35%)까지 줄었다. 아이패드 나뉜 화면도
      // 늘 접는다 — 폰 머리 56 에 얼굴 40 은 터미널 위에 큰 띠로 얹혀 보였다(Rex 는 작은 알약 몇 개뿐이다).
      final beside = PadSplit.inDetail(context);
      final compact = MediaQuery.viewInsetsOf(context).bottom > 0 || beside;
      // 아이패드에서 목록이 펴져 있으면 배치도가 옆에 있다.
      final mates = beside && !PadSplit.listFolded(context) ? const <Pane>[] : _mates;
      final row = !compact && mates.isNotEmpty;
      final barH = (compact ? Look.tap : Look.appBarH) + (row ? RoomFaces.extent : 0);
      final ground = chat
          ? theme.scaffoldBackgroundColor
          : TerminalPalette.forViewer(context, mode: phoneThemeMode.value, source: s.tokens).bg;
      return _StudentFrame(
        accent: accent,
        child: Scaffold(
          // 터미널 보기는 머리와 키 줄까지 격자와 한 바탕이다 — 화면 바탕을 그대로 두면 글 둘레에 더 어두운 띠가 선다.
          backgroundColor: ground,
          // 대화는 앱바 뒤로도 흐른다. 터미널·명령 쪽은 안전 영역이 앱바 높이를 비켜 준다.
          extendBodyBehindAppBar: true,
          appBar: AppBar(
            backgroundColor: Colors.transparent,
            // 아이패드 나뉜 화면에선 뒤로 자리가 목록 접기다 — 칸은 목록 옆에 계속 열려 있다(Rex).
            leading: PadSplit.listToggle(context),
            // 링크로 연 칸 하나는 돌아갈 곳이 없어 뒤로 단추가 안 선다 — 그 자리만큼 띄운다.
            titleSpacing: widget.screen.server.share == null || Navigator.of(context).canPop() ? 0 : 12,
            toolbarHeight: compact ? Look.tap : Look.appBarH,
            bottom: !row
                ? null
                : PreferredSize(
                    preferredSize: const Size.fromHeight(RoomFaces.extent),
                    child: _faces(mates, Axis.horizontal),
                  ),
            // 일하는 칸의 비는 본문을 덮지 않고 머리줄에 떨어져 밑선에서 튄다 — 데스크톱 창과 같다. 글과 단추 뒤로 지난다.
            // 대화 쪽은 대화가 제 위쪽 바탕을 그린다 — 붙는 말이 그 위에 떠야 한다.
            flexibleSpace: ColoredBox(color: chat ? Colors.transparent : ground, child: Align(
              alignment: Alignment.bottomCenter,
              child: SizedBox(
                height: barH,
                child: WeatherScene(
                  workOnly: true,
                  child: WorkWeather(
                    id: pane.viewKey,
                    phase: s.state == TermState.gone ? null : paneIndicatorPhase(pane),
                    doneUntilMs: pane.doneUntilMs,
                    machine: pane.machine,
                    radius: BorderRadius.zero,
                    floor: true,
                    child: const SizedBox.expand(),
                  ),
                ),
              ),
            )),
            title: Row(
              children: [
                // 화면의 주인공은 프사(사진) — 목록의 도트가 여기로 날아와 얼굴이 된다.
                StatusFace(
                  heroTag: 'face-${pane.machine}-${pane.id}',
                  pane: pane,
                  server: widget.screen.server,
                  size: compact ? 28 : 40,
                  live: s.state != TermState.gone,
                  ring: accent,
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          Flexible(
                            child: Text(
                              pane.displayName,
                              style: theme.textTheme.titleMedium,
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                          if ((pane.session ?? '').isNotEmpty) ...[
                            const SizedBox(width: 6),
                            Flexible(child: SessionTag(pane.session!)),
                          ],
                          if ((pane.mirrorOf ?? '').isNotEmpty) ...[
                            const SizedBox(width: 6),
                            MirrorTag(pane.mirrorOf!),
                          ],
                        ],
                      ),
                      Row(
                        children: [
                          // 열 때의 상태 — 허브 칩과 같은 색·말. 연결 상태는 그 뒤에.
                          Flexible(
                            child: Builder(
                              builder: (context) {
                              final st = StatusStyle.of(pane, scheme);
                              // 프사가 뒤에서 도는 일을 가리키는데 글이 「쉬는 중」이면 서로 어긋난다.
                              final behind = paneSignalOf(pane) == PaneSignal.behind;
                              final tone = behind ? scheme.primary : st.color;
                              return Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  if (st.live)
                                    PulseDot(color: st.color, size: 6)
                                  else if (behind)
                                    MovingMark(MarkMotion.layers, size: 11, color: tone)
                                  else
                                    Icon(st.icon, size: 11, color: st.color),
                                  const SizedBox(width: 3),
                                  Flexible(
                                    child: Text(
                                      behind ? pane.behindNames.firstOrNull ?? '백그라운드' : st.label,
                                      maxLines: 1,
                                      overflow: TextOverflow.ellipsis,
                                      style: theme.textTheme.labelSmall
                                          ?.copyWith(
                                            color: tone,
                                            fontWeight: FontWeight.w600,
                                          ),
                                    ),
                                  ),
                                ],
                              );
                              },
                            ),
                          ),
                          Flexible(
                            child: Text(
                              '  ·  ${_stateText(s)}',
                              style: theme.textTheme.labelSmall?.copyWith(
                                color: scheme.onSurfaceVariant,
                              ),
                              overflow: TextOverflow.ellipsis,
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ],
            ),
            // 보기 단추와 닫기 둘뿐이다. 글자는 터미널을 길게 눌러 바로 고른다 — 앱바의 「글자 선택·복사」 시트와
            // 「격자 그대로 보기」는 걷었다(2026-10-07 「상단 버튼은 전환 버튼만 남겨 두자」).
            actions: [
              // 대화 쪽은 데스크톱 Info 처럼 그 칸의 지금·내 프롬프트를 여는 단추 — 터미널로 가는 길은 그 시트 안에 있다.
              if (chat && canChat)
                BarButton(
                  tooltip: '칸 정보',
                  onPressed: () => _showInfo(pane),
                  icon: Icon(Glyphs.info_outline),
                )
              // 닫기 바로 옆 — 아이콘은 누르면 갈 쪽이다. 앱바 밑 전환 줄 44 를 걷어 그만큼 글이 더 보인다.
              else if (second)
                BarButton(
                  tooltip: chat
                      ? '터미널로 보기'
                      : blocks
                      ? '명령으로 보기'
                      : '대화로 보기',
                  onPressed: () =>
                      _choose(chat ? PaneView.terminal : PaneView.chat),
                  icon: Icon(
                    chat
                        ? Glyphs.terminal
                        : blocks
                        ? Glyphs.view_agenda_outlined
                        : Glyphs.forum_outlined,
                  ),
                ),
              if (widget.screen.server.share case final share?)
                Padding(padding: const EdgeInsets.only(left: 4, right: 12), child: ShareBadge(share))
              else BarButton(
                tooltip: 'pane 닫기',
                onPressed: () => _closePane(pane),
                icon: Icon(Glyphs.close),
              ),
            ],
          ),
          body: _besideFaces(beside ? mates : const [], Builder(
            builder: (context) => NotificationListener<ScrollNotification>(
              onNotification: _onPageScroll,
              child: PageView(
                controller: _pages,
                physics: const NeverScrollableScrollPhysics(),
                children: [
                  _page(0, chat ? 1 : 0, _terminalPage(s, pane, chat: chat)),
                  if (blocks) _page(1, chat ? 1 : 0, _blocksPage(s, pane, chat: chat)),
                  if (canChat) _page(1, chat ? 1 : 0, _chatPage(context, s, pane, accent: accent, chat: chat)),
                ],
              ),
            ),
          )),
        ),
      );
    },
  );

  Widget _faces(List<Pane> mates, Axis axis) => UnseenDone(
    panes: RoomHost.current?.unseenMates ?? const {},
    child: RoomFaces(server: widget.screen.server, mates: mates, axis: axis, onVisit: (p) => RoomHost.current?.visitMate(p)),
  );

  /// 목록을 접은 아이패드 — 데스크톱처럼 칸 오른쪽에 얼굴 띠가 선다.
  Widget _besideFaces(List<Pane> mates, Widget body) => mates.isEmpty
      ? body
      : Row(children: [
          Expanded(child: body),
          SafeArea(left: false, child: _faces(mates, Axis.vertical)),
        ]);

  /// 옆으로 밀어 쪽을 넘기는 자리 — 글이 있는 곳뿐이다. 키 줄은 제가 옆으로 굴러 같이 두면 키를 찾다 쪽이 넘어간다.
  Widget _swipeArea(Widget child) => RawGestureDetector(
    behavior: HitTestBehavior.translucent,
    gestures: _swipeGestures,
    child: child,
  );

  /// 링크로 열어 아직 못 쓰는 입력줄이면 그 자리에 세울 말. [shell] 은 셸에 바로 닿는 입력이다.
  String? _locked({required bool shell}) {
    final share = widget.screen.server.share;
    if (share == null || (shell ? share.touch : share.reply || share.touch)) return null;
    return shell ? '입력하려면 컴퓨터에서 켜 주세요' : '답하려면 컴퓨터에서 켜 주세요';
  }

  /// 쪽마다 제 입력줄을 데리고 있다 — 한 입력줄이 바뀌면 터미널 쪽의 높이가 따라 변해 원본 격자까지 다시 접힌다.
  Widget _terminalPage(TermSession s, Pane pane, {required bool chat}) => SafeArea(
    child: Column(
      children: [
        Expanded(
          // 좌우 숨 — 글자가 화면 끝에 닿으면 답답하고, 0열에 잉크가 있는 글자가
          // 잘려 보인다. 학생색 테는 화면 가장자리의 _StudentFrame 이 두른다.
          child: _swipeArea(Padding(
            padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
            child: SelectionArea(
              key: _selection,
              focusNode: _selectionFocus,
              contextMenuBuilder: gridSelectionMenu,
              // 고르기 영역의 가로 끌기(마우스 고르기용)보다 먼저 밀기를 판정한다 —
              // 안쪽에 한 벌 더 둔다. 어느 쪽이 이겨도 같은 쪽 넘김이다.
              child: _selectable(_termGeometry, _termGeometryBox, RawGestureDetector(
                behavior: HitTestBehavior.translucent,
                gestures: _swipeGestures,
                child: _view(s),
              )),
            ),
          )),
        ),
        if (s.note != null) _NoteBar(text: s.note!),
        // 자동 초점은 입력칸이 처음 뜰 때가 아니라 그 뒤 첫 의존 변화(자판 높이 등)에 걸린다 — 덮인 채로
        // 걸리면 찾기 판이 닫히며 위에 연 페이지 밑에서 자판을 끌어올렸다. 맨 위일 때만.
        if (_locked(shell: true) case final why?)
          ShareLocked(why)
        else
          StayPut(child: _terminalComposer(s, pane, autofocus: !chat && ModalRoute.isCurrentOf(context) != false)),
      ],
    ),
  );

  Widget _blocksPage(TermSession s, Pane pane, {required bool chat}) => SafeArea(
    child: Column(
      children: [
        Expanded(
          child: _swipeArea(ShellBlocksView(
            server: widget.screen.server,
            pane: pane,
            session: s,
            onTerminal: _showTerminal,
            onCommand: _locked(shell: true) == null ? _runCommand : null,
            onDraft: _locked(shell: true) == null ? _draftCommand : null,
            input: _chatInput,
            bottomTick: _bottomTick,
            active: _paging || chat,
          )),
        ),
        if (s.note != null) _NoteBar(text: s.note!),
        if (_locked(shell: true) case final why?) ShareLocked(why) else StayPut(child: ChatComposer(
          controller: _chatInput,
          focusNode: _chatFocus,
          enabled: s.state != TermState.gone && !_sending && !_attaching,
          onSend: () => _send(_chatInput, _chatFocus),
          hint: '명령 보내기',
          command: true,
          stopTip: '멈추기 (ctrl-c)',
          // 셸은 도는지를 칸 상태로 모른다 — 프롬프트에서 눌러도 줄만 비워 해가 없다.
          onStop: s.canSend ? () => s.sendText('\x03') : null,
        )),
      ],
    ),
  );

  /// 말풍선 뒤에 내리는 그 칸의 날씨 — 데스크톱의 「터미널 글자 뒤에도 내리기」와 같은 설정을 따른다.
  Widget _weatherBehind(TermSession s, Pane pane) => IgnorePointer(
    child: ValueListenableBuilder(
      valueListenable: weather.settings,
      builder: (_, settings, _) => !settings.behind
          ? const SizedBox.shrink()
          : WeatherScene(
              workOnly: true,
              child: WorkWeather(
                id: '${pane.viewKey}|behind',
                phase: s.state == TermState.gone ? null : paneIndicatorPhase(pane),
                doneUntilMs: pane.doneUntilMs,
                machine: pane.machine,
                radius: BorderRadius.zero,
                behind: true,
                child: const SizedBox.expand(),
              ),
            ),
    ),
  );

  /// 대화는 화면을 다 쓰고 앱바와 입력줄이 그 위에 뜬다 — 뒤로 지나는 글과 그림이 유리에 비친다.
  Widget _chatPage(BuildContext context, TermSession s, Pane pane, {required Color accent, required bool chat}) => SafeArea(
    top: false,
    bottom: false,
    child: Stack(
      children: [
        Positioned.fill(top: MediaQuery.paddingOf(context).top, child: _weatherBehind(s, pane)),
        Positioned.fill(
          child: _swipeArea(WeatherScene(
            child: SelectionArea(
              key: _chatSelection,
              focusNode: _chatSelectionFocus,
              contextMenuBuilder: _chatSelectionMenu,
              child: _selectable(_chatGeometry, _chatGeometryBox, RawGestureDetector(
                behavior: HitTestBehavior.translucent,
                gestures: _swipeGestures,
                child: ConversationView(
                  server: widget.screen.server,
                  conversation: _conversation,
                  jump: _jump,
                  pane: pane,
                  session: s,
                  accent: accent,
                  senderAccents: s.tokens?.characterAccents ?? const {},
                  onTerminal: _showTerminal,
                  bottomTick: _bottomTick,
                  active: _paging || chat,
                  draft: _chatInput,
                  top: MediaQuery.paddingOf(context).top,
                  bottom: _chatFoot,
                ),
              )),
            ),
          )),
        ),
        Positioned(
          left: 0,
          right: 0,
          bottom: 0,
          child: MeasuredHeight(
            onHeight: (h) => setState(() => _chatFoot = h),
            child: ComposerShore(
              child: StayPut(child: SafeArea(
                top: false,
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    if (s.note != null) _NoteBar(text: s.note!),
                    if (_locked(shell: false) case final why?) ShareLocked(why) else ChatComposer(
                      controller: _chatInput,
                      focusNode: _chatFocus,
                      header: pane.cwd.isEmpty ? null : ConversationPlace(server: widget.screen.server, pane: pane, session: s),
                      enabled: s.state != TermState.gone && !_sending && !_attaching,
                      onSend: () => _send(_chatInput, _chatFocus),
                      leading: widget.screen.server.share == null ? _photoButton(s, pane, chat: true) : null,
                      // 숨은 동안은 미리보기를 풀지 않는다 — 보이는 순간 다시 그린다.
                      photos: chat ? _pendingPhotos : const [],
                      files: chat ? [for (final f in _pendingFiles) f.name] : const [],
                      onRemovePhoto: (i) => _removeAttachment(photo: i),
                      onRemoveFile: (i) => _removeAttachment(file: i),
                      onStop: pane.isBusy && s.canSend ? () => s.sendText('\x1b') : null,
                    ),
                  ],
                ),
              )),
            ),
          ),
        ),
      ],
    ),
  );

  /// 키 줄과 그 아래 입력줄. 눕힌 폰은 둘을 한 줄에 — 입력칸 왼쪽, 키 줄 오른쪽(design.md 「터미널」).
  Widget _terminalComposer(
    TermSession s,
    Pane pane, {
    required bool autofocus,
  }) {
    final flat = flatComposer(MediaQuery.sizeOf(context));
    final keys = AbsorbPointer(
      absorbing: _attaching,
      child: _KeyBar(
        session: s,
        ctrl: _ctrl,
        onCtrl: () => setState(() => _ctrl = !_ctrl),
        onKey: _toBottom,
        onSubmit: () => setState(_clearPending),
        onPalette: () => unawaited(showPalette(context, paneId: widget.screen.pane.viewKey)),
      ),
    );
    final padding = flat ? const EdgeInsets.only(left: 8) : const EdgeInsets.fromLTRB(8, 0, 8, 8);
    final field = _live
        ? _LiveBar(
            controller: _input,
            focusNode: _inputFocus,
            enabled: s.canSend && !_attaching,
            autofocus: autofocus,
            padding: padding,
            onChanged: _onLiveChanged,
            onSubmit: _liveSubmit,
            onDraft: _toggleLive,
          )
        : _ReplyBar(
            controller: _input,
            focusNode: _inputFocus,
            enabled: s.state != TermState.gone && !_sending && !_attaching,
            padding: padding,
            onSend: () => _send(_input, _inputFocus),
            onLive: _toggleLive,
          );
    if (flat) {
      return Row(
        children: [
          if (widget.screen.server.share == null) _photoButton(s, pane),
          Expanded(flex: 2, child: field),
          Expanded(flex: 3, child: keys),
        ],
      );
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        Row(children: [if (widget.screen.server.share == null) _photoButton(s, pane), Expanded(child: keys)]),
        field,
      ],
    );
  }

  /// 붙인 것은 원본 입력상자에 `[Image #N]`·경로로 이미 들어가 있고 하나만 골라 지울 길이 없다 — 상자를 비우고(^E^U)
  /// 남은 것을 다시 넣는다. 대화 보기의 글은 폰 입력칸에 있으니 상자에는 붙인 것뿐이다.
  Future<void> _removeAttachment({int? photo, int? file}) async {
    if (_sending || _attaching) return;
    if ((photo ?? -1) >= _pendingPhotos.length || (file ?? -1) >= _pendingFiles.length) return;
    final session = _session;
    final pane = _pane;
    if (!session.canSend) {
      _toast('다시 연결되면 뺄 수 있어요.');
      return;
    }
    setState(() {
      _attaching = true;
      if (photo != null) _pendingPhotos.removeAt(photo);
      if (file != null) _pendingFiles.removeAt(file);
    });
    final keep = List.of(_pendingPhotos);
    var pasted = 0;
    try {
      session.sendText('\x05\x15');
      // 지우기는 소켓, 붙이기는 HTTP 라 순서가 보장되지 않는다 — 붙인 사진이 먼저 닿으면 지우기에 같이 쓸린다.
      await Future<void>.delayed(TermSession.enterGap);
      for (final p in keep) {
        await widget.screen.server.pasteImage(pane.id, p, machine: pane.machine);
        pasted++;
      }
      for (final f in _pendingFiles) {
        session.sendText(_pathPaste(f.path));
      }
    } on ServerException catch (e) {
      if (mounted) {
        setState(() => _pendingPhotos.removeRange(pasted, _pendingPhotos.length));
        _toast('남은 사진을 다시 붙이지 못했어요 — ${e.message}');
      }
    } finally {
      if (mounted) setState(() => _attaching = false);
    }
  }

  /// 앞뒤 빈칸 — 앞 자리표나 뒤에 칠 글과 한 덩이가 되지 않게.
  static String _pathPaste(String path) => '\x1b[200~ $path \x1b[201~';

  static const _imageExtensions = {'png', 'jpg', 'jpeg', 'heic', 'heif', 'gif', 'webp', 'bmp', 'tif', 'tiff'};

  /// 고른 파일·공유로 받은 것을 붙인다. 그림은 사진처럼 붙여 학생이 그림으로 보고, 나머지는 그 기계에 두고 경로를 상자에 넣는다.
  Future<void> _attachLocal(List<LocalFile> files, {required bool chat}) async {
    final pane = _pane;
    final session = _session;
    var added = 0;
    for (final f in files) {
      if (!mounted || _pane.id != pane.id || _pane.machine != pane.machine) return;
      try {
        final bytes = await XFile(f.path).readAsBytes();
        final ext = f.name.contains('.') ? f.name.split('.').last.toLowerCase() : '';
        Uint8List? png;
        if (f.image || _imageExtensions.contains(ext)) {
          try {
            png = await normalizeAttachmentImage(bytes);
          } on ServerException {
            png = null;
          }
        }
        if (png != null) {
          await widget.screen.server.pasteImage(pane.id, png, machine: pane.machine);
          if (mounted) setState(() => _pendingPhotos.add(png!));
        } else {
          final path = await widget.screen.server.attachFile(pane.id, f.name, bytes, machine: pane.machine);
          if (!await _waitSendable(session)) throw const ServerException('연결이 끊겨 파일 경로를 넣지 못했어요.');
          session.sendText(_pathPaste(path));
          if (mounted) setState(() => _pendingFiles.add((name: f.name, path: path)));
        }
        added++;
      } on ServerException catch (e) {
        if (mounted) _toast('${f.name} — ${e.message}');
      } catch (_) {
        if (mounted) _toast('${f.name} 을 읽지 못했어요.');
      }
    }
    if (mounted) setState(() => _bottomTick++);
    if (mounted && added > 0 && !chat) _toast('입력창에 붙였어요. 보내기를 누르면 함께 전달돼요.');
  }

  /// 공유로 막 연 화면은 소켓이 아직 안 섰을 수 있다.
  Future<bool> _waitSendable(TermSession session) async {
    for (var i = 0; i < 50 && !session.canSend; i++) {
      if (!mounted) return false;
      await Future<void>.delayed(const Duration(milliseconds: 200));
    }
    return session.canSend;
  }

  Future<void> _takeShare(SharedDrop drop) async {
    final text = drop.text.trim();
    if (text.isNotEmpty) {
      // 쓰던 글은 그대로 두고 그 뒤에 잇는다.
      final draft = _chatInput.text.trimRight();
      final joined = draft.isEmpty ? text : '$draft\n$text';
      _chatInput.value = TextEditingValue(text: joined, selection: TextSelection.collapsed(offset: joined.length));
    }
    if (drop.files.isEmpty) return;
    setState(() => _attaching = true);
    try {
      await _attachLocal(drop.files, chat: true);
    } finally {
      if (mounted) setState(() => _attaching = false);
    }
  }

  Widget _photoButton(TermSession s, Pane pane, {bool chat = false}) => PhotoAttachmentButton(
    server: widget.screen.server,
    pane: pane,
    // 대화 보기는 입력줄 위 미리보기가 같은 말을 한다 — 알림 띠가 입력줄을 덮지 않게.
    confirm: !chat,
    pickImage: widget.screen.pickImage ?? pickAttachmentImage,
    editImage: widget.screen.editImage,
    enabled:
        s.state == TermState.connected &&
        !_sending &&
        !pane.isShell &&
        !pane.isWebShell,
    disabledReason: pane.isShell || pane.isWebShell
        ? '캐릭터가 도는 창에서만 사진을 붙일 수 있어요. 셸에서는 먼저 claude 를 띄워 주세요.'
        : s.state == TermState.connected
        ? '보내는 중이에요. 잠시 뒤 다시 눌러 주세요.'
        : '연결이 끊겨 사진을 붙일 수 없어요. 다시 연결되면 켜져요.',
    onBusy: (busy) => setState(() => _attaching = busy),
    onAttached: (photo) => setState(() {
      _pendingPhotos.add(photo);
      _bottomTick++;
    }),
    pickFiles: widget.screen.pickFiles ?? (canPickFiles ? pickAttachmentFiles : null),
    onFiles: (files) => _attachLocal(files, chat: chat),
  );

  Widget _view(TermSession s) {
    final tokens = s.tokens;
    final palette = TerminalPalette.forViewer(
      context,
      mode: phoneThemeMode.value,
      source: tokens,
    );
    final pane = _pane;
    return WrappedCanvas(
      onOpenLink: (href) => showResultLink(context, widget.screen.server, href, cwd: pane.cwd, machine: pane.machine),
      grid: s.grid,
      images: s.images,
      history: s.history,
      historyVersion: s.historyVersion,
      version: s.grid.version + s.historyVersion,
      palette: palette,
      bottomTick: _bottomTick,
      initialScroll: widget.screen.initialScroll,
      composing: _live ? _composing : null,
      onViewport: s.setViewport,
      onWheel: s.scrollsApp ? s.wheel : null,
      fullScreen: s.grid.alt,
      artServer: widget.screen.server,
      artMachine: pane.machine,
      // 웹 셸엔 학생이 없다 — 데스크톱 pane 만 학생 꾸밈을 입는다.
      student: pane.isWebShell
          ? null
          : StudentStyle(
              slug: pane.slug,
              name: pane.name,
              userName: pane.userName,
              accent: studentAccent(context, pane, tokens),
              bg: palette.bg,
              codex: pane.harness == 'codex',
              session: pane.session,
              branch: pane.branch,
              project: pane.cwd
                  .split('/')
                  .where((s) => s.isNotEmpty)
                  .lastOrNull,
              cwd: pane.cwd,
            ),
    );
  }
}

/// 터미널 ↔ 대화 밀기의 손가락 판정(design.md 「터미널 ↔ 대화 밀기」).
///
/// - 가로가 세로의 [Look.swipeRatio] 배 이상일 때만 받는다. 세로 스크롤은 세로 18 에서 곧바로
///   받으니 그보다 비스듬한 밀기는 읽기 스크롤로 간다.
/// - 안쪽 가로 스크롤(코드 칸·표)은 더 깊어 먼저 판정받고 각도 조건도 없어, 밀 거리가 있으면
///   그쪽이 이긴다. 내용이 칸에 다 들어가 밀 거리가 없으면 쪽 넘김이 받는다.
/// - [starts] 가 거절한 자리(뒤로 가기 띠 등)에서 시작한 손가락은 아예 보지 않는다.
class _ViewSwipe extends HorizontalDragGestureRecognizer {
  // 다른 손이 없으면 손을 뗄 때 경기장이 남은 우리에게 이김을 넘긴다 — 문턱을 못 넘은
  // 비스듬한 밀기가 그때 튕김으로 쪽을 넘기지 않게, 문턱을 넘은 밀기만 끈다.
  _ViewSwipe({super.debugOwner}) {
    onlyAcceptDragOnThreshold = true;
  }

  bool Function(Offset global) starts = _anywhere;
  static bool _anywhere(Offset _) => true;
  Offset _moved = Offset.zero;

  @override
  bool isPointerAllowed(PointerEvent event) =>
      starts(event.position) && super.isPointerAllowed(event);

  @override
  void addAllowedPointer(PointerDownEvent event) {
    _moved = Offset.zero;
    super.addAllowedPointer(event);
  }

  @override
  void addAllowedPointerPanZoom(PointerPanZoomStartEvent event) {
    _moved = Offset.zero;
    super.addAllowedPointerPanZoom(event);
  }

  @override
  void handleEvent(PointerEvent event) {
    if (event is PointerMoveEvent) _moved += event.delta;
    if (event is PointerPanZoomUpdateEvent) _moved = event.pan;
    super.handleEvent(event);
  }

  @override
  bool hasSufficientGlobalDistanceToAccept(
    PointerDeviceKind pointerDeviceKind,
    double? deviceTouchSlop,
  ) =>
      super.hasSufficientGlobalDistanceToAccept(
        pointerDeviceKind,
        deviceTouchSlop,
      ) &&
      _moved.dx.abs() >= _moved.dy.abs() * Look.swipeRatio;
}

/// 밀어 둔 쪽도 그대로 — 대화를 다시 받거나 터미널 스크롤이 맨 아래로 돌아가지 않게.
class _KeepPage extends StatefulWidget {
  const _KeepPage({required this.child});

  final Widget child;

  @override
  State<_KeepPage> createState() => _KeepPageState();
}

class _KeepPageState extends State<_KeepPage>
    with AutomaticKeepAliveClientMixin {
  @override
  bool get wantKeepAlive => true;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return widget.child;
  }
}

class _NoteBar extends StatelessWidget {
  const _NoteBar({required this.text});

  final String text;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return Container(
      width: double.infinity,
      decoration: BoxDecoration(border: Border(top: BorderSide(color: scheme.outline))),
      padding: const EdgeInsets.symmetric(horizontal: Look.pagePad, vertical: 8),
      child: Text(text, style: Theme.of(context).textTheme.bodySmall),
    );
  }
}

/// 터미널 키 줄 — 보이는 키와 차례는 설정 「터미널 → 키 줄」(`keyBarLayout`)을 따른다.
class _KeyBar extends StatelessWidget {
  const _KeyBar({
    required this.session,
    required this.ctrl,
    required this.onCtrl,
    required this.onKey,
    required this.onSubmit,
    required this.onPalette,
  });

  final TermSession session;
  final bool ctrl;
  final VoidCallback onCtrl;

  /// 키를 보낸 뒤 — 화면을 맨 아래로.
  final VoidCallback onKey;
  final VoidCallback onSubmit;
  final VoidCallback onPalette;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder<KeyBarLayout>(
    valueListenable: keyBarLayout,
    builder: (context, layout, _) => KeyRow(
      keys: [
        for (final pad in keyPads(layout.shown))
          KeyPad(
            children: [
              for (final key in pad)
                KeyPadButton.term(key, selected: key == TermKey.ctrl && ctrl, onTap: _action(key)),
            ],
          ),
      ],
    ),
  );

  VoidCallback _action(TermKey key) {
    final s = session;
    VoidCallback tap(void Function() send) => () {
      if (!s.canSend) return;
      send();
      onKey();
    };
    return switch (key) {
      TermKey.palette => onPalette,
      TermKey.esc => tap(() => s.sendText('\x1b')),
      TermKey.tab => tap(() => s.sendText('\t')),
      TermKey.ctrl => onCtrl,
      TermKey.interrupt => tap(() => s.ctrl('c')),
      TermKey.background => tap(() => s.ctrl('b')),
      TermKey.left => tap(() => s.arrow('D')),
      TermKey.down => tap(() => s.arrow('B')),
      TermKey.up => tap(() => s.arrow('A')),
      TermKey.right => tap(() => s.arrow('C')),
      TermKey.backspace => tap(() => s.sendText('\x7f')),
      // 줄바꿈 — 데스크톱의 Shift+Enter 와 같은 바이트(LF). claude·codex 둘 다
      // CR 은 제출, 맨 LF 는 줄바꿈으로 읽는다. 폰 자판엔 Shift+Enter 가 없어
      // 여러 줄 프롬프트를 칠 길이 없었다(2026-09-17 지적).
      TermKey.newline => tap(() => s.sendText('\n')),
      TermKey.enter => tap(() {
        s.sendText('\r');
        onSubmit();
      }),
      TermKey.backTab => tap(() => s.sendText('\x1b[Z')),
      // 화살표처럼 응용 커서 모드면 SS3 — 하드웨어 Home/End 와 같은 줄을 앱이 다르게 읽지 않게.
      TermKey.home => tap(() => s.arrow('H')),
      TermKey.end => tap(() => s.arrow('F')),
      TermKey.pageUp => tap(() => s.sendText('\x1b[5~')),
      TermKey.pageDown => tap(() => s.sendText('\x1b[6~')),
      TermKey.delete => tap(() => s.sendText('\x1b[3~')),
    };
  }
}

class _ReplyBar extends StatelessWidget {
  const _ReplyBar({
    required this.controller,
    required this.focusNode,
    required this.enabled,
    required this.padding,
    required this.onSend,
    required this.onLive,
  });

  final TextEditingController controller;
  final FocusNode focusNode;
  final bool enabled;
  final EdgeInsets padding;
  final VoidCallback onSend;

  /// 바로 치기로 돌아가기.
  final VoidCallback onLive;

  static const _hint = '적어 두고 한 번에 보내기…';

  @override
  Widget build(BuildContext context) {
    final live = IconButton(onPressed: onLive, icon: Icon(Glyphs.keyboard_alt_outlined), tooltip: '바로 치기');
    // iOS 는 Rex 처럼 떠 있는 카드 — 글칸이 위, 바로 치기·보내기 줄이 아래.
    if (isApple(context)) {
      return ComposerCard(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _field(composerField(_hint)),
            Row(children: [live, const Spacer(), _send(Look.appleSend)]),
          ],
        ),
      );
    }
    return Padding(
      padding: padding,
      child: Row(
        children: [
          live,
          Expanded(child: _field(const InputDecoration(hintText: _hint))),
          const SizedBox(width: 8),
          _send(Look.tap),
        ],
      ),
    );
  }

  Widget _field(InputDecoration decoration) => TextField(
    controller: controller,
    focusNode: focusNode,
    enabled: enabled,
    autocorrect: false,
    enableSuggestions: false,
    minLines: 1,
    maxLines: Look.inputMaxLines,
    textInputAction: TextInputAction.send,
    onSubmitted: (_) => onSend(),
    // 16px 아래로 내리면 iOS 가 포커스 때 화면을 확대한다.
    style: const TextStyle(fontSize: 16),
    decoration: decoration,
  );

  Widget _send(double size) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) => SendButton(
      ready: controller.text.trim().isNotEmpty,
      onPressed: enabled ? onSend : null,
      round: size < Look.tap,
      size: size,
    ),
  );
}

/// 바로 치기 칸 — 친 글자는 화면의 입력상자에 붙고, 이 칸에도 그대로 보인다(칸이
/// 비어 보이면 어디에 치는지 모른다 — 2026-09-06 「이러면 폼에는 없어」). 엔터로 보내면
/// 칸이 비고 화면의 입력상자는 그대로다.
class _LiveBar extends StatelessWidget {
  const _LiveBar({
    required this.controller,
    required this.focusNode,
    required this.enabled,
    required this.autofocus,
    required this.padding,
    required this.onChanged,
    required this.onSubmit,
    required this.onDraft,
  });

  final TextEditingController controller;
  final FocusNode focusNode;
  final bool enabled;
  final EdgeInsets padding;

  /// 열 때 대화 쪽이면 끈다 — 숨은 칸이 초점을 잡아 자판이 뜨면 안 된다.
  final bool autofocus;
  final ValueChanged<String> onChanged;
  final VoidCallback onSubmit;

  /// 적어 두고 보내기로 바꾸기.
  final VoidCallback onDraft;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final apple = isApple(context);
    final row = Row(
        children: [
          IconButton(
            onPressed: onDraft,
            icon: Icon(Glyphs.edit_note),
            tooltip: '적어 두고 한 번에 보내기',
          ),
          Expanded(
            child: TextField(
              controller: controller,
              focusNode: focusNode,
              enabled: enabled,
              autofocus: autofocus,
              autocorrect: false,
              enableSuggestions: false,
              textCapitalization: TextCapitalization.none,
              smartDashesType: SmartDashesType.disabled,
              smartQuotesType: SmartQuotesType.disabled,
              maxLines: 1,
              textInputAction: TextInputAction.send,
              onChanged: onChanged,
              onSubmitted: (_) => onSubmit(),
              // 16px 아래로 내리면 iOS 가 포커스 때 화면을 확대한다.
              style: const TextStyle(fontSize: 16),
              decoration: apple
                  ? composerField('치는 대로 화면에 붙는다')
                  : InputDecoration(
                      hintText: '치는 대로 화면에 붙는다',
                      hintStyle: TextStyle(color: scheme.onSurfaceVariant),
                    ),
            ),
          ),
        ],
      );
    // iOS 는 적어 두기 칸과 같은 떠 있는 카드다(Rex) — 두 칸을 오가도 입력줄 모양이 그대로다.
    return apple ? ComposerCard(child: row) : Padding(padding: padding, child: row);
  }
}

/// 학생색 테를 폰 화면 가장자리 전체에 — 상태바·홈 막대까지 한 겹으로 감싸 그 학생의
/// 화면 안에 들어와 있는 느낌을 준다(2026-09-08 지시 「폰 화면 전체에 뜨게, 몰입감 있게」).
/// 바깥 선 하나에 안쪽으로 옅은 빛띠 하나. 모서리는 아이폰 화면 모서리를 따라 둥글다.
class _StudentFrame extends StatelessWidget {
  const _StudentFrame({required this.accent, required this.child});

  final Color accent;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    // 테는 창 전체에 두고 키보드가 그 위를 덮게 둔다 — 키보드 위로 테를 끌어올리면 밑변이
    // 따로 생겨 틀 안의 틀이 된다(2026-09-08 지시, Setlog 앱 참고: 키보드가 떠도 테는 그대로).
    final radius = BorderRadius.circular(
      screenCornerRadius(MediaQuery.sizeOf(context)),
    );
    Widget line(Color color, double width) => IgnorePointer(
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: radius,
          border: Border.all(color: color, width: width),
        ),
      ),
    );
    return Stack(
      fit: StackFit.expand,
      children: [
        child,
        line(accent.withValues(alpha: 0.10), 9),
        line(accent, 2.5),
      ],
    );
  }
}

/// 눕힌 폰인가 — 입력칸과 키 줄을 한 줄에 둔다. 아이패드 가로는 높아서 세로와 같은 두 줄이다.
bool flatComposer(Size screen) =>
    screen.width > screen.height && screen.height < Look.flatComposerMaxH;

/// 돌린 뒤에도 자판 높이가 0 인데 입력칸이 초점을 쥐고 있나(폰만). 아이패드는 하드웨어 자판·자판 숨김 단추로
/// 초점을 쥔 채 높이가 0 일 수 있어 건드리지 않는다.
bool keyboardLostOnTurn({required Size screen, required bool focused, required double inset}) =>
    focused && inset == 0 && screen.shortestSide < Look.flatComposerMaxH;
