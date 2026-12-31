import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show mapEquals;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../device_wash.dart';
import '../app_release.dart';
import '../release_notice.dart';
import '../room_faces.dart';
import '../approvals.dart';
import '../connection.dart';
import '../background_grace.dart';
import '../hub_activity.dart';
import '../hub_model.dart';
import '../home_widget.dart';
import '../hub_actions.dart';
import '../hub_menu.dart';
import '../hub_prefs.dart';
import '../hub_snapshot.dart';
import '../look.dart';
import '../machine_look.dart';
import '../number_keys.dart';
import '../server.dart';
import '../status_style.dart';
import '../twins_loading.dart';
import '../weather/card.dart';
import '../weather/model.dart';
import '../weather/scene.dart';
import '../wide_layout.dart';
import 'activity_list.dart';
import 'controls.dart';
import 'notes_sheet.dart';
import 'offline_hub.dart';
import 'palette.dart';
import 'pane_actions.dart';
import 'share_page.dart';
import 'settings.dart';
import 'settings_look.dart';
import 'settings_window.dart';
import 'terminal.dart';
import 'desktop_tools.dart';
import 'desktop_controls.dart';
import 'hub_devices.dart';
import 'hub_drag.dart';
import 'hub_head.dart';
import 'hub_order.dart';
import 'hub_rooms.dart';
import 'hub_swipe.dart';
import '../glyphs.dart';
import '../pane_signal.dart';
import 'pad_split.dart';
import 'screen_mirror.dart';
import '../documents/documents_tab.dart';

export '../machine_look.dart' show parseHexColor;

part 'hub_interactions.dart';

/// 첫 화면 — 기계·방별 학생 목록. 기다리는 학생이 맨 위에 선다.
class HubScreen extends StatefulWidget {
  const HubScreen({
    super.key,
    required this.server,
    required this.onChangeAddress,
    this.prefs,
    this.snapshots,
    this.offline = false,
    this.connection,
  });

  final Server server;
  final Future<void> Function() onChangeAddress;

  /// 닿는 데스크톱이 없다 — 지난 목록만 흐리게 보이고, 학생을 누르면 마지막으로 본 화면을 연다. 연결이 서면 새 허브로 바뀐다.
  final bool offline;

  /// 계정 연결 — 끊긴 허브의 띠·계정 시트가 로그인 상태·기기 목록·다시 확인을 여기서 읽는다.
  final ConnectionController? connection;

  /// 지난 목록 저장소. 없으면 앱 전체의 것.
  final HubSnapshots? snapshots;

  /// 보기 설정 저장소. 없으면(테스트) 고른 것이 이 화면에서만 산다.
  final HubPrefs? prefs;

  /// 새 버전을 묻지 못했거나(끊김·관리자 아님) 붙들어 주지 않는 옛 관문이면 이만큼 쉬고 다시 묻는다.
  static const releaseRetry = Duration(seconds: 30);

  /// 새 버전 알림을 두는 시간 — 놓쳐도 설정의 버전 카드가 같은 버전을 늘 보인다.
  static const releaseOffer = Duration(seconds: 12);

  @override
  State<HubScreen> createState() => _HubScreenState();
}

class _HubScreenState extends State<HubScreen> with HubInteractions implements PaletteHost, RoomHost {
  late final HubModel _model = HubModel(
    widget.server,
    prefs: widget.prefs,
    snapshots: widget.snapshots,
    offline: widget.offline,
  );
  @override
  HubModel get hubModel => _model;

  /// 목록과 기기 색표 — 색표는 관문 기준 기기 설정에서 따로 온다. 승인 요청은 활동 보기의 물음 미리보기 재료.
  late final Listenable _shown = Listenable.merge([_model, machineLooks, ApprovalCenter.instance, newRoomBusy]);

  /// 기기마다 마지막으로 연 칸. 아이패드에서 기기를 고르면 오른쪽 판이 거기로 간다.
  final _lastPane = <String, String>{};

  /// 방마다 마지막으로 연 칸 — ⌘숫자가 그리로 돌아간다.
  final _lastInRoom = <(String, String), String>{};

  /// 오른쪽 판에 열어 둔 칸(`Pane.viewKey`) — 그 칸에 테를 두른다.
  String? _beside;

  /// 찾기 판에서 방으로 갈 때 굴릴 자리 — 기기 안 방 차례로 잡아 같은 이름 방이 둘이어도 겹치지 않는다.
  final Map<(String, int), GlobalKey> _roomKeys = {};

  @override
  void initState() {
    super.initState();
    PaletteHost.current = this;
    RoomHost.current = this;
    BackgroundGrace.instance.addListener(_graceChanged);
    HardwareKeyboard.instance.addHandler(_onNumberKey);
    unawaited(KeyboardAttached.instance.watch());
    if (!widget.offline) {
      _model.addListener(_feedWidget);
      HomeWidgetFeed.instance.pull = _pullForWidget;
    }
    _model.start();
    if (!widget.offline && !_shared) unawaited(_watchReleases());
  }

  /// 링크로 연 허브 — 보고 여는 것뿐이다. 방·칸을 고치는 것과 설정·알림은 컴퓨터가 받지 않으니 세우지 않는다.
  bool get _shared => widget.server.share != null;

  /// 끊긴 화면은 지금 일을 모르니 홈 화면 위젯을 건드리지 않는다 — 비워 버리면 「비가 그쳤어요」가 된다.
  void _feedWidget() {
    if (_model.sections.any((s) => s.online)) HomeWidgetFeed.instance.put(widget.server, _groups());
  }

  Future<void> _pullForWidget() async {
    await _model.refresh();
    if (!mounted || !_model.sections.any((s) => s.online)) return;
    await HomeWidgetFeed.instance.putNow(widget.server, _groups());
  }

  /// 이 실행에서 이미 알린 빌드 — 앱으로 돌아올 때마다 같은 버전을 또 알리지 않는다.
  String? _offered;

  // 앞에 있는 동안 관문의 「판이 바뀌면 곧바로 답하는」 길에 늘 하나 매달려 있다 — 쓰는 중에 올라온 버전도 그 순간 알린다.
  /// 지금 도는 지켜보기의 번호 — 뒤로 가면 올려 앞 것을 멈춘다.
  int _releaseRun = 0;
  Timer? _releaseNap;
  Completer<void>? _releaseWake;

  Future<void> _watchReleases() async {
    _stopWatchingReleases();
    final run = ++_releaseRun;
    String? seen;
    while (mounted && run == _releaseRun) {
      final w = await widget.server.watchRelease(have: seen);
      if (!mounted || run != _releaseRun) return;
      if (w != null) {
        seen = w.release?.build ?? '';
        final r = w.release;
        if (r != null) _offerRelease(r);
      }
      if (w == null || !w.waits) {
        final nap = Completer<void>();
        _releaseWake = nap;
        _releaseNap = Timer(HubScreen.releaseRetry, nap.complete);
        await nap.future;
      }
    }
  }

  void _stopWatchingReleases() {
    _releaseRun++;
    _releaseNap?.cancel();
    _releaseNap = null;
    final wake = _releaseWake;
    _releaseWake = null;
    if (wake != null && !wake.isCompleted) wake.complete();
  }

  void _offerRelease(AppRelease r) {
    if (!r.newer || r.build == _offered) return;
    _offered = r.build;
    final overlay = Navigator.of(context, rootNavigator: true).overlay;
    if (overlay == null) return;
    final notice = ReleaseNotice.show(
      overlay,
      title: '새 버전이 있어요',
      body: '설치하는 동안 앱이 닫혀요',
      action: '업데이트',
      badge: ReleaseBadge.fresh,
      duration: HubScreen.releaseOffer,
    );
    unawaited(notice.closed.then((pressed) {
      if (pressed && mounted) unawaited(installRelease(context, r, from: '위쪽 알림'));
    }));
  }

  @override
  void dispose() {
    if (identical(PaletteHost.current, this)) PaletteHost.current = null;
    if (identical(RoomHost.current, this)) RoomHost.current = null;
    BackgroundGrace.instance.removeListener(_graceChanged);
    HardwareKeyboard.instance.removeHandler(_onNumberKey);
    _stopWatchingReleases();
    _model.removeListener(_feedWidget);
    HomeWidgetFeed.instance.drop();
    if (HomeWidgetFeed.instance.pull == _pullForWidget) HomeWidgetFeed.instance.pull = null;
    _model.dispose();
    super.dispose();
  }

  /// 다른 앱에 다녀오는 동안은 목록 받기·롱폴을 그대로 둔다 — 그 시간이 다 됐을 때만 닫는다.
  void _graceChanged() {
    if (BackgroundGrace.instance.live) {
      _model.start();
      if (!widget.offline && !_shared) unawaited(_watchReleases());
    } else {
      _model.stop();
      _stopWatchingReleases();
    }
  }

  @override
  Listenable get roomChanges => _model;

  @override
  List<Pane> roomMates(String viewKey) {
    for (final section in _model.sections) {
      if (!section.online) continue;
      for (final room in section.rooms) {
        if (room.panes.any((p) => p.viewKey == viewKey)) return room.mates(viewKey);
      }
    }
    return const [];
  }

  @override
  Set<String> get unseenMates => widget.offline ? const {} : unseenDone(_model.sections, _model.notes);

  @override
  void visitMate(Pane pane) => _open(pane, swap: true);

  @override
  void arrived(Pane pane) {
    final s = _settle(pane);
    if (s != null && s != _model.shown) {
      if (_hubScroll.hasClients) _hubScroll.jumpTo(0);
      unawaited(_model.show(s));
    }
    setState(() => _beside = pane.viewKey);
  }

  /// 연 칸을 그 기기와 방의 마지막 칸으로 적고 방을 편다 — 돌아왔을 때, 아이패드면 옆에 열어 둔 동안, 그 칸의 방이 펴져 있다.
  HubSection? _settle(Pane pane) {
    HubSection? home;
    for (final s in _model.sections) {
      for (final r in s.rooms) {
        if (!r.panes.any((p) => p.viewKey == pane.viewKey)) continue;
        home ??= s;
        _lastPane[s.layoutKey] = pane.viewKey;
        _lastInRoom[(s.layoutKey, r.layoutKey)] = pane.viewKey;
        unawaited(_model.openRoom(s, r));
      }
    }
    return home;
  }

  @override
  void _open(Pane pane, {bool swap = false}) {
    _settle(pane);
    final server = widget.server;
    Widget page(BuildContext _) => TerminalScreen(key: ValueKey(pane.viewKey), server: server, pane: pane);
    if (PadSplit.open(pane.viewKey, page, title: pane.displayName, subtitle: pane.session)) {
      setState(() => _beside = pane.viewKey);
      return;
    }
    if (swap) {
      unawaited(Navigator.of(context).pushReplacement(SwapRoute(builder: page)));
    } else {
      Navigator.of(context).push(MaterialPageRoute<void>(builder: page));
    }
  }

  @override
  Future<void> _paneSheet(HubSection s, HubRoom room, Pane p) => showPaneSheet(
    context,
    server: widget.server,
    room: room,
    rooms: s.rooms,
    pane: p,
    machine: s.route,
    onOpen: _open,
    onChanged: _model.refresh,
    onHide: () => _hidePanes([p]),
    onSelect: () => _select([p]),
    onSubagents: () => _showSubagents(p),
  );

  Future<void> _roomSheet(HubSection s, HubRoom room) => showRoomSheet(
    context,
    server: widget.server,
    room: room,
    machine: s.route,
    onChanged: _model.refresh,
    onHide: () => _hidePanes(room.panes),
  );

  Future<void> _newRoom(HubSection s) => newRoom(
    context,
    server: widget.server,
    machine: s.route,
    onChanged: _model.refresh,
    deviceName: _deviceName(s),
    onOpen: _open,
  );

  void _openAccount() {
    final connection = widget.connection;
    if (connection == null) return;
    unawaited(showAccountSheet(context, connection: connection));
  }

  void _openFrozen(Pane pane) => unawaited(openFrozenPane(context, widget.server, pane));

  void _openDocs() {
    final server = widget.offline ? null : widget.server;
    unawaited(Navigator.of(context).push(MaterialPageRoute<void>(
      builder: (_) => DocumentsTab(key: ObjectKey(server), server: server),
    )));
  }

  /// 알림 — 지금 손이 갈 칸과 안 읽은 쪽지가 한 판에 선다.
  void _openBell({void Function(Pane)? onOpen}) => unawaited(NotesSheet.show(
    context,
    model: _model,
    server: widget.server,
    onOpen: onOpen ?? _open,
    now: (context, open) {
      // 일하는 중인 칸은 알릴 것이 아니다 — 방 화면이 이미 말한다.
      final groups = [for (final g in _groups()) if (g.state != ActivityState.working) g];
      return groups.isEmpty
          ? null
          : ActivityBoard(server: widget.server, groups: groups, deviceName: _deviceName, onOpen: open);
    },
  ));

  Widget _settings({SettingsPage start = SettingsPage.general, VoidCallback? onClose}) {
    final navigator = Navigator.of(context);
    final connection = widget.connection;
    final session = widget.server.account;
    return SettingsScreen(
      server: widget.server,
      onChangeAddress: widget.onChangeAddress,
      devices: _model.sections.length,
      hub: _model,
      onDocs: _openDocs,
      start: start,
      onClose: onClose,
      requestDeletion: connection == null || session == null
          ? null
          : (receipt, password) => connection.requestAccountDeletion(session, receipt, password),
      onAccountDeleted: connection == null || session == null
          ? null
          : (status) async {
              navigator.popUntil((route) => route.isFirst);
              await connection.accountDeleted(session, status);
            },
    );
  }

  Future<void> _refresh() => widget.offline ? (widget.connection?.retry() ?? Future<void>.value()) : _model.refresh();

  /// 허브 위에 쌓인 화면(칸 화면·설정)을 걷어 허브로 — 찾기 판은 칸 화면에서도 열린다.
  void _toHub() {
    final mine = ModalRoute.of(context);
    if (mine != null && !mine.isCurrent) Navigator.of(context).popUntil((r) => r == mine);
  }

  void _openFromPalette(Pane p, {required bool online}) {
    _toHub();
    online ? _open(p) : _openFrozen(p);
  }

  /// 찾기 판에서 고른 방까지 — 다른 기기면 바꾸고, 접혔으면 펴고 굴린다.
  Future<void> _goToRoom(HubSection s, int index) async {
    final glide = Look.still(context) ? Duration.zero : const Duration(milliseconds: 320);
    _toHub();
    await _model.show(s);
    final rooms = _model.orderedRooms(s);
    if (index < rooms.length) await _model.openRoom(s, rooms[index]);
    final spot = _roomKeys.putIfAbsent((s.layoutKey, index), GlobalKey.new);
    await WidgetsBinding.instance.endOfFrame;
    if (!mounted || !_hubScroll.hasClients) return;
    // 목록은 보이는 기기 묶음만 짓는다 — 아직 안 지은 방이면 위에서부터 한 화면씩 내려가며 찾는다.
    if (spot.currentContext == null) {
      _hubScroll.jumpTo(0);
      for (var i = 0; i < 40 && mounted && spot.currentContext == null; i++) {
        final pos = _hubScroll.position;
        if (pos.pixels >= pos.maxScrollExtent) break;
        _hubScroll.jumpTo(math.min(pos.pixels + pos.viewportDimension * 0.8, pos.maxScrollExtent));
        await WidgetsBinding.instance.endOfFrame;
      }
    }
    final target = spot.currentContext;
    if (target == null || !target.mounted) return;
    await Scrollable.ensureVisible(
      target,
      alignment: 0.02,
      duration: glide,
      curve: Curves.easeOutCubic,
    );
  }

  /// [key] 는 `Pane.viewKey` — 옛 `Pane.id`(`%N`)도 기기 사이에 하나뿐이면 받는다.
  ({HubSection section, HubRoom? room, Pane pane})? _paneByKey(String key) {
    final byId = <({HubSection section, HubRoom? room, Pane pane})>[];
    for (final s in _model.orderedSections) {
      for (final (room, p) in [
        for (final r in s.rooms) for (final p in r.panes) (r, p),
        for (final p in s.webShells) (null, p),
      ]) {
        if (p.viewKey == key) return (section: s, room: room, pane: p);
        if (p.id == key) byId.add((section: s, room: room, pane: p));
      }
    }
    return byId.length == 1 ? byId.single : null;
  }

  @override
  List<PaletteItem> paletteItems({String? paneKey}) {
    final view = _model.view;
    final hidden = view.hidden;
    final items = <PaletteItem>[];
    final here = paneKey == null ? null : _paneByKey(paneKey);
    if (here != null && here.section.online && here.room != null) {
      final (s, room, p) = (here.section, here.room!, here.pane);
      items.add(PaletteItem(
        group: PaletteGroup.pane,
        title: '칸 메뉴',
        subtitle: '옆에 칸 추가 · 자리 바꾸기 · PC에서 보기 · 닫기',
        keywords: 'pane 분할 옮기기 이동 크기 비율 닫기 에이전트 시작 숨기기',
        icon: Glyphs.more_horiz,
        run: () => showPaneSheet(
          context,
          server: widget.server,
          room: room,
          rooms: s.rooms,
          pane: p,
          machine: s.route,
          onOpen: (q) => _openFromPalette(q, online: true),
          onChanged: _model.refresh,
          onHide: () => _hidePanes([p]),
          onSubagents: () => _showSubagents(p),
        ),
      ));
    }
    PaletteItem act(String title, IconData icon, FutureOr<void> Function() run,
            {String? subtitle, String keywords = '', bool checked = false}) =>
        PaletteItem(
          group: PaletteGroup.action,
          title: title,
          subtitle: subtitle,
          keywords: keywords,
          icon: icon,
          checked: checked,
          run: run,
        );
    if (!widget.offline) {
      items.add(act(
        '알림',
        Glyphs.notifications_outlined,
        () => _openBell(onOpen: (q) => _openFromPalette(q, online: true)),
        subtitle: _model.unread > 0 ? '안 읽은 쪽지 ${_model.unread}' : '답을 기다리는 칸 · 쪽지',
        keywords: '활동 종 쪽지 기다림 승인 질문 하는 중 끝냄 막힘 답',
      ));
    }
    void setView(HubView next) {
      _toHub();
      unawaited(_model.setView(next));
    }
    for (final s in _model.orderedSections) {
      final label = s.machine ?? '';
      items.add(act('기기 보기 · ${_deviceName(s)}', Glyphs.devices_outlined, () => setView(view.copyWith(machine: label)),
          keywords: '기기 따라가기', checked: _model.shown == s));
    }
    if (_model.sections.length > 1 || _model.sections.any((s) => s.rooms.length > 1)) {
      items.add(act('목록 순서', Glyphs.swap_vert, () => HubOrderSheet.show(context, _model), keywords: '정렬 차례 기기 방'));
    }
    if (hidden.isNotEmpty) {
      items.add(act('숨긴 칸 다시 보이기', Glyphs.visibility_outlined, () {
        _toHub();
        _showHidden();
      }, keywords: '숨김'));
    }
    items.add(act('문서', HubMenuItem.docs.icon, () {
      _toHub();
      _openDocs();
    }, keywords: '파일 폴더 마크다운'));
    items.add(act('목록 새로 고침', Glyphs.refresh, _refresh, keywords: '다시 받기'));
    if (widget.offline) {
      items.add(act('계정·연결', Glyphs.manage_accounts_outlined, _openAccount, keywords: '로그인 기기 마지막으로 본 대화'));
    } else {
      items.add(act('설정', Glyphs.settings_outlined, () {
        _toHub();
        _openSettings();
      }, keywords: '계정 기기 앱'));
      items.add(act('외형', Glyphs.palette_outlined, () {
        if (settingsFloats(context)) {
          _toHub();
          return _openSettings(SettingsPage.look);
        }
        unawaited(Navigator.of(context).push(MaterialPageRoute<void>(
          builder: (_) => LookSettingsScreen(server: widget.server),
        )));
      }, subtitle: '설정', keywords: '밝기 어둡게 다크 색 강조 모서리 날씨 테마'));
    }
    for (final s in _model.orderedSections.where((s) => s.online)) {
      final name = _deviceName(s);
      items.add(act('$name에 새 방', Glyphs.add, () => _newRoom(s), keywords: '방 만들기 창'));
      items.add(act('$name PC 기능', Glyphs.more_horiz, () {
        unawaited(openDesktopTools(context, server: widget.server, machine: s.route, title: name));
      }, keywords: '화면 거울 개발 서버 브라우저'));
    }
    for (final s in _model.orderedSections) {
      final device = _deviceName(s);
      for (final (room, p) in [
        for (final r in _model.orderedRooms(s)) for (final p in r.panes) (roomName(r.title), p),
        for (final p in s.webShells) ('창 밖 셸', p),
      ]) {
        if (p.closed || hidden.contains(p.viewKey)) continue;
        items.add(PaletteItem(
          group: PaletteGroup.session,
          title: p.rowTitle,
          subtitle: [room, device, if (!s.online) '끊김'].join(' · '),
          keywords: [p.displayName, p.mapTitle, p.cwd, ?p.branch, ?p.slug, p.statusWord].join(' '),
          pane: p,
          server: widget.server,
          attention: s.online && p.needsYou,
          run: () => _openFromPalette(p, online: s.online),
        ));
      }
    }
    for (final s in _model.orderedSections) {
      final device = _deviceName(s);
      for (final (i, r) in _model.orderedRooms(s).indexed) {
        final cut = r.title.indexOf(' · ');
        items.add(PaletteItem(
          group: PaletteGroup.room,
          title: roomName(r.title),
          subtitle: [device, if (cut >= 0) r.title.substring(cut + 3)].join(' · '),
          icon: Glyphs.meeting_room_outlined,
          run: () => _goToRoom(s, i),
        ));
      }
    }
    return items;
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _shown,
    builder: (context, _) {
      // 아이패드는 바깥(PadSplit)이 바탕 한 장을 그려 거기서 물들인다.
      final outer = context.dependOnInheritedWidgetOfExactType<PlainBackdrop>()?.clear ?? false;
      final tint = _deviceTint();
      final colors = _deviceColors();
      if (shownDeviceColor.value != tint || !mapEquals(deviceColors.value, colors)) {
        WidgetsBinding.instance.addPostFrameCallback((_) {
          if (!mounted) return;
          shownDeviceColor.value = tint;
          deviceColors.value = colors;
        });
      }
      final screen = DeviceWash(
        tint: outer ? null : tint,
        child: Builder(builder: (context) => TwinBackdrop(
          child: Scaffold(
            backgroundColor: Colors.transparent,
            resizeToAvoidBottomInset: false,
            appBar: _topBar(),
            body: Stack(
              fit: StackFit.expand,
              children: [
                WeatherScene(child: _body(Theme.of(context))),
                // 지난번 목록을 먼저 그렸다 — 새 목록이 닿을 때까지 위에 얇게 「확인 중」.
                if (_model.showingCached) const Positioned(top: 0, left: 0, right: 0, child: TwinBar()),
                if (_manipulating) const Positioned(top: 0, left: 0, right: 0, child: LinearProgressIndicator()),
                if (_actionDock)
                  Positioned(left: 12, right: 12, bottom: 8, child: SafeArea(
                    child: HubActionDock(
                      count: _chosenPanes.length, drag: _dragData, busy: _manipulating,
                      onAction: _dropAction,
                      onCancel: () { _dragEnd(); setState(_chosen.clear); },
                    ),
                  )),
              ],
            ),
          ),
        )),
      );
      return UnseenDone(
        panes: unseenMates,
        child: screen,
      );
    },
  );

  /// 칸을 끌거나 고르는 중 — 아래에 동작 판이 뜬다.
  bool get _actionDock => _dragData != null || _chosen.isNotEmpty;

  /// 설정 — 폰은 밀어 여는 화면, 아이패드는 허브를 뒤에 둔 채 떠 있는 창.
  void _openSettings([SettingsPage start = SettingsPage.general]) {
    if (!settingsFloats(context)) {
      unawaited(Navigator.of(context).push(MaterialPageRoute<void>(builder: (_) => _settings(start: start))));
      return;
    }
    unawaited(showSettingsWindow(context, (close) => _settings(start: start, onClose: close)));
  }

  List<ActivityGroup> _groups() => widget.offline
      ? const []
      : activityGroups(
          _model.orderedSections,
          notes: _model.notes,
          hidden: _model.view.hidden,
          now: DateTime.now(),
          approvalLine: _approvalLine,
        );

  /// 맨 위 이름 줄. 끊긴 허브는 지금 일도 데스크톱 설정도 몰라 알림·새 방이 없고, 설정 자리에 계정·연결을 둔다.
  HubTopBar _topBar() {
    final shown = _model.shown;
    final devices = _devices();
    HubMenuAction? action(HubMenuItem item) {
      if (_shared && item != HubMenuItem.shape) return null;
      final run = switch (item) {
        HubMenuItem.find => () => unawaited(showPalette(context)),
        HubMenuItem.bell => widget.offline ? null : _openBell,
        HubMenuItem.settings => widget.offline ? _openAccount : _openSettings,
        HubMenuItem.docs => _openDocs,
        HubMenuItem.shape => () => unawaited(_model.setView(_model.view.copyWith(list: !_model.view.list))),
        HubMenuItem.order => () => unawaited(HubOrderSheet.show(context, _model)),
        HubMenuItem.tools => shown != null && shown.online && !widget.offline ? () => _openTools(shown) : null,
        HubMenuItem.newRoom => shown != null && shown.online && !widget.offline ? () => unawaited(_newRoom(shown)) : null,
      };
      if (run == null) return null;
      final making = item == HubMenuItem.newRoom && newRoomBusy.value.contains(shown!.route ?? '');
      final bell = item == HubMenuItem.bell;
      return (
        item: item,
        run: making ? null : run,
        count: bell ? _model.unread : 0,
        dot: bell && anyoneWaiting(_model.sections, _model.view.hidden),
        account: widget.offline && item == HubMenuItem.settings,
        list: _model.view.list,
      );
    }
    final menu = _model.view.menu;
    return HubTopBar(
      name: shown == null ? _model.rootName ?? '이 기계' : _deviceName(shown),
      devices: devices,
      shown: _shownKey(devices),
      menu: [
        for (final item in {...menu.shown, if (widget.offline) HubMenuItem.docs}) ?action(item),
      ],
      onDevices: _model.view.deviceRow || _shared ? null : (anchor) => unawaited(_pickDevice(anchor)),
      trailing: widget.server.share == null ? null : ShareBadge(widget.server.share!),
    );
  }

  void _openTools(HubSection s) =>
      unawaited(openDesktopTools(context, server: widget.server, machine: s.route, title: _deviceName(s)));

  Future<void> _pickDevice(Rect anchor) async {
    final shown = _model.shown;
    final devices = _devices();
    final key = await showHubDevices(
      context,
      anchor: anchor,
      devices: devices,
      shown: _shownKey(devices),
      more: [
        (icon: Glyphs.swap_vert, label: '목록 순서', run: () => unawaited(HubOrderSheet.show(context, _model))),
        if (shown != null && shown.online && !widget.offline)
          (icon: Glyphs.computer_outlined, label: 'PC 기능', run: () => _openTools(shown)),
      ],
    );
    if (key != null && mounted) _goToDevice(key);
  }

  HubSection? _sectionOf(String key) => _model.orderedSections.where((s) => (s.machine ?? '') == key).firstOrNull;

  /// 합쳐진 사본을 펴 두었으면 남은 하나가 선 것으로 보인다.
  String _shownKey(List<HubDevice> devices) {
    final key = _model.shown?.machine ?? '';
    return devices.isEmpty || devices.any((d) => d.key == key) ? key : devices.first.key;
  }

  void _goToDevice(String key) {
    final s = _sectionOf(key);
    if (s == null || s == _model.shown) return;
    if (_hubScroll.hasClients) _hubScroll.jumpTo(0);
    unawaited(_model.show(s));
    _enterDevice(s);
  }

  /// 기기에 서는 방들, 보이는 차례대로. ⌘번호가 이 차례다.
  List<({HubRoom source, HubRoom room})> _shownRooms(HubSection s) => [
    for (final source in _model.orderedRooms(s))
      if (source.visible(_model.view.hidden) case final room when room.panes.isNotEmpty) (source: source, room: room),
  ];

  bool _onNumberKey(KeyEvent e) {
    if (e is KeyUpEvent || !mounted) return false;
    final keys = HardwareKeyboard.instance;
    final pressed = numberKey(
      e.physicalKey,
      alt: keys.isAltPressed,
      meta: keys.isMetaPressed,
      ctrl: keys.isControlPressed,
      shift: keys.isShiftPressed,
    );
    if (pressed == null || !_takesKeys) return false;
    switch (pressed.target) {
      case NumberKeyTarget.device:
        final devices = _devices();
        if (devices.length < 2 || pressed.index >= devices.length) return false;
        if (e is KeyDownEvent) _keyDevice(devices[pressed.index].key);
      case NumberKeyTarget.room:
        final s = _model.shown;
        final rooms = s == null ? const <({HubRoom source, HubRoom room})>[] : _shownRooms(s);
        if (pressed.index >= rooms.length) return false;
        if (e is KeyDownEvent) _keyRoom(s!, rooms[pressed.index]);
    }
    return true;
  }

  /// 허브나 칸 화면이 맨 앞일 때만 듣는다. 다른 기기 화면을 조작하는 중이면 그 기기로 갈 키다.
  bool get _takesKeys {
    if (FocusManager.instance.primaryFocus?.context?.findAncestorWidgetOfExactType<ScreenMirrorScreen>() != null) return false;
    return (ModalRoute.of(context)?.isCurrent ?? true) || (!PadSplit.isSplit && TerminalScreen.front != null);
  }

  /// 폰에서 칸을 보던 중이면 목록으로 돌아와 그 기기를 편다.
  void _keyDevice(String key) {
    final hub = ModalRoute.of(context);
    if (hub != null && !hub.isCurrent) Navigator.of(context).popUntil((r) => r == hub);
    _goToDevice(key);
  }

  void _keyRoom(HubSection s, ({HubRoom source, HubRoom room}) at) {
    if (!s.online || widget.offline) {
      unawaited(_model.openRoom(s, at.source));
      return;
    }
    final last = _lastInRoom[(s.layoutKey, at.source.layoutKey)];
    final pane = at.room.panes.where((p) => p.viewKey == last).firstOrNull ?? at.room.panes.first;
    final front = TerminalScreen.front;
    if (front != pane.viewKey) _open(pane, swap: front != null);
  }

  String _deviceName(HubSection s) =>
      machineName(s.machine ?? _model.rootName ?? '이 기계', route: s.route, local: s.machine == null);

  /// 그 칸에서 열린 원격 승인 요청의 한 줄 — 활동 줄의 물음 미리보기.
  String? _approvalLine(Pane p) {
    final center = ApprovalCenter.instance;
    for (final a in center.pending) {
      if (center.fromPane(a, pane: p.id, machine: p.machine)) return a.headline;
    }
    return null;
  }

  Widget _body(ThemeData theme) {
    final sections = _model.orderedSections;
    final shown = _model.shown;
    final row = shown != null && _model.view.deviceRow ? _deviceTabs() : const <Widget>[];
    final children = <Widget>[
      if (shown != null && !shown.online)
        Padding(
          key: const Key('hub-seen'),
          padding: const EdgeInsets.fromLTRB(4, 2, 4, 4),
          child: Text(_seenLabel(shown), style: theme.textTheme.labelMedium?.copyWith(color: theme.colorScheme.error)),
        ),
      if (shown != null && shown.online)
        if (_model.diskOf(shown.machine == null ? null : shown.route) case final disk?) _DiskWarning(disk: disk),
    ];
    if (_model.view.hidden.isNotEmpty) {
      children.add(TextButton.icon(
        key: const Key('hub-hidden'),
        onPressed: _showHidden, icon: Icon(Glyphs.visibility_off_outlined),
        label: Text('숨긴 칸 ${_allHubPanes.where((p) => _model.view.hidden.contains(p.viewKey)).length}개 · 다시 보이기'),
      ));
    }
    if (widget.offline && widget.connection != null) {
      children.add(OfflineBand(connection: widget.connection!, onOpen: _openAccount));
    }
    if (_model.error != null) {
      children.add(ErrorBand(text: _model.error!, onRetry: _refresh));
    }
    if (sections.isEmpty && _model.error == null) {
      children.add(
        const Padding(
          padding: EdgeInsets.only(top: Look.groupGap * 2),
          child: TwinsLoading(label: '캐릭터 목록을 받는 중', size: Look.twinsSmall),
        ),
      );
    }
    if (shown != null) children.addAll(_sectionParts(shown, theme));
    // 당기면 쌍둥이가 내려온다 — 머티리얼 빙글이 대신(design.md 「쌍둥이 결」).
    final list = CustomScrollView(
      key: _scrollViewport,
      controller: _hubScroll,
      physics: twinsScroll,
      slivers: [
        twinsRefreshSliver(_refresh),
        SliverPadding(
          padding: EdgeInsets.fromLTRB(
            Look.pagePad,
            0,
            Look.pagePad,
            hubListBottom(actionDock: _actionDock) + MediaQuery.paddingOf(context).bottom,
          ),
          sliver: SliverList.list(children: [...row, for (final child in children) HubSwipeMoves(key: child.key == null ? null : ValueKey((HubSwipeMoves, child.key)), child: child)]),
        ),
      ],
    );
    final devices = _devices();
    return HubDeviceSwipe(devices: devices, shown: _shownKey(devices), onGo: _goToDevice, child: list);
  }

  /// 화면 바탕에 번질 색 — 펴 둔 기기의 것이다. 기기가 하나뿐이면 가를 것이 없고, 끊긴 기기는 색 없이 둔다.
  Color? _deviceTint() {
    final devices = _devices();
    if (devices.length < 2) return null;
    final shown = devices.where((d) => d.key == _shownKey(devices)).firstOrNull;
    return shown != null && shown.online ? shown.color : null;
  }

  /// 연 칸이 제 기기의 색을 찾는 표. 칸은 기기 이름이 아니라 route 를 든다.
  Map<String?, Color> _deviceColors() {
    final devices = {for (final d in _devices()) if (d.online) d.key: d.color};
    if (_devices().length < 2) return const {};
    return {
      for (final s in _model.sections)
        if (devices[s.machine ?? ''] case final color?) ...{
          s.route: color,
          for (final p in [...s.rooms.expand((r) => r.panes), ...s.webShells]) p.machine: color,
        },
    };
  }

  /// 고를 수 있는 기기들 — 이름 뒤의 목록과 기기 줄이 함께 쓴다.
  List<HubDevice> _devices() => hubDeviceTabs(_model, offline: widget.offline);

  /// 기기 줄 — 기기가 둘 이상일 때만. 설정에서 이름 뒤로 접을 수 있다.
  List<Widget> _deviceTabs() {
    final devices = _devices();
    if (devices.length < 2) return const [];
    return [
      HubDeviceTabs(
        key: const Key('hub-devices'),
        shown: _shownKey(devices),
        devices: devices,
        onPick: _goToDevice,
        onOrder: (keys) => unawaited(_model.orderDevices([for (final k in keys) _sectionOf(k)!.layoutKey])),
      ),
    ];
  }

  /// 나란히 선 화면이면 오른쪽 판도 고른 기기로 간다 — 그 기기에서 마지막으로 연 칸, 없으면 펴 둔 방의 첫 칸. 끊겼거나 칸이 없으면
  /// 갈 데가 없어 목록만 바뀐다. 폰은 목록이 곧 화면이라 칸을 저절로 열지 않는다.
  void _enterDevice(HubSection s) {
    if (!PadSplit.isSplit || !s.online || widget.offline) return;
    final rooms = [for (final r in _model.orderedRooms(s)) r.visible(_model.view.hidden)];
    final panes = [for (final r in rooms) ...r.panes];
    final last = _lastPane[s.layoutKey];
    final room = _model.openRoomsOf(s).lastOrNull;
    final pane = panes.where((p) => p.viewKey == last).firstOrNull ??
        rooms.where((r) => r.layoutKey == room).expand((r) => r.panes).firstOrNull ??
        panes.firstOrNull;
    if (pane != null) _open(pane);
  }

  /// 「끊김 · 15:32」. 앱을 켜고 아직 데스크톱을 확인하는 중이면 끊겼다고 단정하지 않는다.
  String _seenLabel(HubSection s) {
    final checking = widget.offline && widget.connection?.phase == ConnectionPhase.checking;
    return '${checking ? '확인 중' : '끊김'} · ${lastSeenLabel(s.seenAt)}';
  }

  /// 펴 둔 기기의 방들.
  List<Widget> _sectionParts(HubSection s, ThemeData theme) {
    final parts = <Widget>[];
    final making = newRoomBusy.value.contains(s.route ?? '');
    if (s.online && s.rooms.isEmpty) {
      parts.add(
        TwinsNotice(
          text: '아직 캐릭터가 없어요',
          action: _shared ? null : FilledButton.icon(
            onPressed: making ? null : () => _newRoom(s),
            icon: Icon(Glyphs.add, size: Look.iconSize),
            label: const Text('새 방'),
          ),
        ),
      );
    }
    final folds = _model.view.fold;
    final openKeys = _model.openRoomsOf(s);
    final tap = s.online ? _tapPane : _openFrozen;
    // 끊긴 방은 끌기·고르기 없이 누르면 마지막으로 본 화면 — 닿지 않는 기기에 화면을 열지 않는다.
    final wrap = s.online && !_shared ? (Pane p, Widget child) => _wrapPane(p, child, online: true) : null;
    final rooms = <Widget>[];
    for (final (roomIndex, (source: sourceRoom, :room)) in _shownRooms(s).indexed) {
      final chosen = openKeys.contains(sourceRoom.layoutKey);
      final open = !folds || chosen || _sprung == (s.layoutKey, sourceRoom.layoutKey);
      void menu() => _shared ? null : s.online ? unawaited(_roomSheet(s, sourceRoom)) : explainOffline(context, '방을 고칠');
      final block = HubRoomBlock(
        server: widget.server,
        room: room,
        online: s.online,
        folds: folds,
        open: open,
        list: _model.view.list,
        current: PadSplit.isSplit ? _beside : _lastPane[s.layoutKey],
        number: roomIndex < 9 ? roomIndex + 1 : null,
        onHead: folds ? () => unawaited(_model.openRoom(s, sourceRoom, open: !chosen)) : menu,
        onMenu: menu,
        onOpen: tap,
        wrapPane: wrap,
        onSubagents: _showSubagents,
      );
      rooms.add(
        KeyedSubtree(
          key: ValueKey((s.layoutKey, sourceRoom.layoutKey)),
          child: KeyedSubtree(
            key: _roomKeys.putIfAbsent((s.layoutKey, roomIndex), GlobalKey.new),
            child: open || !s.online
                ? WeatherCard(
                    id: 'room:${s.machine ?? ''}|${room.title}',
                    mood: moodOf(room.panes.map((p) => weatherMood(StatusStyle.of(p, theme.colorScheme).mood))),
                    child: block,
                  )
                : HubRoomSpring(
                    onSpring: () => setState(() => _sprung = (s.layoutKey, sourceRoom.layoutKey)),
                    child: block,
                  ),
          ),
        ),
      );
    }
    // 웹 터미널·도구가 연 셸은 데스크톱 방 밖에 산다 — 첫 방에 섞으면 정체 모를 「셸」로 보인다.
    final webShells = s.webShells.where((p) => !_model.view.hidden.contains(p.viewKey)).toList();
    if (webShells.isNotEmpty) {
      rooms.add(HubRoomBlock(
        key: const Key('hub-web-shells'),
        server: widget.server,
        room: HubRoom(title: '창 밖 셸', panes: webShells),
        online: s.online,
        list: _model.view.list,
        onHead: () => _notice('데스크톱 창에 없는 셸이에요 — 웹 터미널이나 도구가 열었어요'),
        onOpen: s.online ? _open : _openFrozen,
      ));
    }
    if (rooms.isNotEmpty) {
      final board = Masonry(children: rooms);
      parts.add(s.online ? board : Opacity(key: ValueKey('stale-${s.route ?? ''}'), opacity: Look.staleFade, child: board));
    }
    return parts;
  }
}

/// 기기 탭 밑 디스크 경고 — 문턱 아래(주의색)·곧 멈출 만큼(위험색). 캐시·앱 데이터는 지우지 않고 큰 곳만 알린다.
class _DiskWarning extends StatelessWidget {
  const _DiskWarning({required this.disk});

  final DiskStatus disk;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final tone = disk.critical ? scheme.error : StatusStyle.attention;
    final ink = disk.critical ? scheme.error : machineInk(StatusStyle.attention, scheme.surface);
    return Padding(
      padding: const EdgeInsets.only(bottom: Look.cardGap),
      child: Semantics(
        container: true,
        label: '${disk.headline}. ${disk.detail}',
        child: Container(
          padding: const EdgeInsets.all(Look.cardPad),
          decoration: BoxDecoration(
            color: tone.withValues(alpha: 0.10),
            borderRadius: BorderRadius.circular(Look.radius),
            border: Border.all(color: tone.withValues(alpha: 0.55), width: Look.border),
          ),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Icon(Glyphs.warning_amber_rounded, size: Look.iconSize, color: ink),
              const SizedBox(width: Look.cardGap),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      disk.headline,
                      style: theme.textTheme.titleSmall?.copyWith(
                        fontSize: Look.body,
                        fontWeight: FontWeight.w700,
                        color: ink,
                      ),
                    ),
                    const SizedBox(height: Look.rowGap * 2),
                    Text(
                      disk.detail,
                      style: theme.textTheme.bodySmall?.copyWith(
                        fontSize: Look.sub,
                        color: scheme.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
