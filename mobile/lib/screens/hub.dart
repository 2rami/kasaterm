import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../app_release.dart';
import '../apple_look.dart';
import '../release_notice.dart';
import '../approvals.dart';
import '../connection.dart';
import '../background_grace.dart';
import '../hub_activity.dart';
import '../hub_model.dart';
import '../conversation_cache.dart';
import '../hub_actions.dart';
import '../hub_prefs.dart';
import '../hub_snapshot.dart';
import '../look.dart';
import '../machine_look.dart';
import '../server.dart';
import '../status_style.dart';
import '../student_art.dart';
import '../student_walk.dart';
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
import 'settings.dart';
import 'settings_look.dart';
import 'settings_window.dart';
import 'terminal.dart';
import 'desktop_tools.dart';
import 'desktop_controls.dart';
import 'hub_bar.dart';
import 'hub_device_drag.dart';
import 'hub_drag.dart';
import 'hub_order.dart';
import '../glyphs.dart';
import '../pane_signal.dart';
import 'pad_split.dart';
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

  /// 닿는 데스크톱이 없다 — 지난 목록만 흐리게 보이고, 학생을 누르면 저장한 대화를 연다. 연결이 서면 새 허브로 바뀐다.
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

class _HubScreenState extends State<HubScreen> with HubInteractions implements PaletteHost {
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

  /// 지금 탭(design.md 「허브 탭 막대」). 이 화면이 사는 동안만 기억한다.
  HubTab _tab = HubTab.rooms;

  /// 한 번 연 문서·설정은 탭을 옮겨도 그 자리에 둔다.
  final _opened = <HubTab>{};

  /// 본문이 지도 대신 활동 묶음 목록이다(design.md 「허브 활동 보기」).
  bool get _activity => _tab == HubTab.activity;
  final Map<ActivityState, GlobalKey> _groupSpots = {for (final state in ActivityState.values) state: GlobalKey()};

  /// 찾기 판에서 방으로 갈 때 굴릴 자리 — 기기 안 방 차례로 잡아 같은 이름 방이 둘이어도 겹치지 않는다.
  final Map<(String, int), GlobalKey> _roomKeys = {};

  @override
  void initState() {
    super.initState();
    PaletteHost.current = this;
    BackgroundGrace.instance.addListener(_graceChanged);
    _model.addListener(_warmConversations);
    _model.start();
    _warmConversations();
    if (!widget.offline) unawaited(_watchReleases());
  }

  void _warmConversations() {
    ConversationCache.of(widget.server).warm([
      for (final section in _model.visible.where((s) => s.online))
        for (final room in section.rooms) ...room.panes,
    ]);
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
      action: '설치',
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
    BackgroundGrace.instance.removeListener(_graceChanged);
    _stopWatchingReleases();
    _model.removeListener(_warmConversations);
    _model.dispose();
    super.dispose();
  }

  /// 다른 앱에 다녀오는 동안은 목록 받기·롱폴을 그대로 둔다 — 그 시간이 다 됐을 때만 닫는다.
  void _graceChanged() {
    if (BackgroundGrace.instance.live) {
      _model.start();
      if (!widget.offline) unawaited(_watchReleases());
    } else {
      _model.stop();
      _stopWatchingReleases();
    }
  }

  @override
  void _open(Pane pane) {
    final server = widget.server;
    Widget page(BuildContext _) => TerminalScreen(key: ValueKey(pane.viewKey), server: server, pane: pane);
    if (PadSplit.open(pane.viewKey, page, title: pane.displayName, subtitle: pane.session)) return;
    Navigator.of(context).push(MaterialPageRoute<void>(builder: page));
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

  Widget _docs() {
    final server = widget.offline ? null : widget.server;
    return DocumentsTab(key: ObjectKey(server), server: server);
  }

  Widget _settings({SettingsPage start = SettingsPage.general, VoidCallback? onClose}) {
    final navigator = Navigator.of(context);
    final connection = widget.connection;
    final session = widget.server.account;
    return SettingsScreen(
      server: widget.server,
      onChangeAddress: widget.onChangeAddress,
      devices: _model.sections.length,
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

  /// 찾기 판에서 고른 방까지 — 활동 보기면 지도로, 기기 보기에 빠졌거나 접혔으면 펴고 굴린다.
  Future<void> _goToRoom(HubSection s, int index) async {
    final glide = Look.still(context) ? Duration.zero : const Duration(milliseconds: 320);
    _toHub();
    _setActivity(false);
    if (!_model.visible.any((v) => v.layoutKey == s.layoutKey)) {
      await _model.setView(_model.view.copyWith(clearMachine: true));
    }
    if (_model.view.isFolded(s.machine)) await _model.toggleFold(s);
    final rooms = _model.orderedRooms(s);
    if (index < rooms.length && _model.view.isRoomFolded(s.layoutKey, rooms[index].layoutKey)) {
      await _model.toggleRoomFold(s, rooms[index]);
    }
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
      items.add(_activity
          ? act('지도로 돌아가기', Glyphs.map_outlined, () {
              _toHub();
              _setActivity(false);
            }, keywords: '활동 지도')
          : act('활동 보기', Glyphs.pending_actions_outlined, () {
              _toHub();
              _setActivity(true);
            }, subtitle: '답을 기다리는 칸 · 일하는 칸 · 안 본 답', keywords: '기다림 승인 질문 하는 중'));
      items.add(act(
        '캐릭터 쪽지',
        Glyphs.notifications_outlined,
        () => NotesSheet.show(context, model: _model, server: widget.server, onOpen: (q) => _openFromPalette(q, online: true)),
        subtitle: _model.unread > 0 ? '안 읽은 쪽지 ${_model.unread}' : null,
        keywords: '알림 종 끝냄 막힘 답',
      ));
    }
    void setView(HubView next) {
      _toHub();
      _setActivity(false);
      unawaited(_model.setView(next));
    }
    for (final (shape, label, icon) in [
      (HubShape.list, '목록', Glyphs.view_list_outlined),
      (HubShape.map, '배치도', Glyphs.grid_view_outlined),
    ]) {
      items.add(act('보기 · $label', icon, () => setView(view.copyWith(shape: shape)),
          keywords: '모양', checked: view.shape == shape));
    }
    items.add(act('기기 보기 · 전체', Glyphs.devices_outlined, () => setView(view.copyWith(clearMachine: true)),
        keywords: '기기 따라가기', checked: view.machine == null));
    for (final s in _model.orderedSections) {
      final label = s.machine ?? '';
      items.add(act('기기 보기 · ${_deviceName(s)}', Glyphs.devices_outlined, () => setView(view.copyWith(machine: label)),
          keywords: '기기 따라가기', checked: view.machine == label));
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
    items.add(act('목록 새로 고침', Glyphs.refresh, _refresh, keywords: '다시 받기'));
    if (widget.offline) {
      items.add(act('계정·연결', Glyphs.manage_accounts_outlined, _openAccount, keywords: '로그인 기기 저장한 대화'));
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
      final theme = Theme.of(context);
      final media = MediaQuery.of(context);
      // 탭 막대가 덮는 만큼 — 문서·설정 목록이 마지막 줄을 막대 위로 끌어올린다.
      final under = media.copyWith(
        padding: media.padding.copyWith(bottom: media.padding.bottom + hubBarHeight + Look.dockGap),
      );
      Widget tab(HubTab at, Widget Function() page) {
        if (_tab == at) _opened.add(at);
        final on = _tab == at;
        return Offstage(
          offstage: !on,
          child: TickerMode(
            enabled: on,
            child: ExcludeFocus(
              excluding: !on,
              child: _opened.contains(at) ? MediaQuery(data: under, child: page()) : const SizedBox.shrink(),
            ),
          ),
        );
      }

      final rooms = _tab == HubTab.rooms || _activity;
      final screen = PopScope(
        canPop: _tab == HubTab.rooms,
        onPopInvokedWithResult: (popped, _) {
          if (!popped) _setTab(HubTab.rooms);
        },
        child: TwinBackdrop(
          child: Scaffold(
            backgroundColor: Colors.transparent,
            // 자판이 뜨면 막대는 그 뒤에 남는다. 줄어드는 것은 탭 화면의 제 Scaffold 다.
            resizeToAvoidBottomInset: false,
            body: Stack(
              fit: StackFit.expand,
              children: [
                Offstage(offstage: !rooms, child: TickerMode(enabled: rooms, child: _roomsPage(context, theme))),
                tab(HubTab.docs, _docs),
                if (!widget.offline) tab(HubTab.settings, _settings),
                if (!_actionDock)
                  Positioned(
                    left: 0,
                    right: 0,
                    bottom: 0,
                    child: SafeArea(
                      top: false,
                      minimum: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.dockGap),
                      child: HubBar(
                        tab: _tab,
                        onTab: (to) => to == HubTab.settings ? _openSettings() : _setTab(to),
                        onAccount: widget.offline ? _openAccount : null,
                        waiting: !widget.offline && anyoneWaiting(_model.visible, _model.view.hidden),
                      ),
                    ),
                  ),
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
        ),
      );
      return UnseenDone(
        panes: widget.offline ? const {} : unseenDone(_model.sections, _model.notes),
        child: screen,
      );
    },
  );

  /// 칸을 끌거나 고르는 중 — 아래 동작 판이 떠 있을 자리라 아래 줄은 비킨다.
  bool get _actionDock => _dragData != null || _chosen.isNotEmpty;

  /// 설정 — 폰은 탭, 아이패드는 허브를 뒤에 둔 채 떠 있는 창.
  void _openSettings([SettingsPage start = SettingsPage.general]) {
    if (!settingsFloats(context)) return _setTab(HubTab.settings);
    unawaited(showSettingsWindow(context, (close) => _settings(start: start, onClose: close)));
  }

  void _setActivity(bool on) => _setTab(on ? HubTab.activity : HubTab.rooms);

  void _setTab(HubTab to) {
    // 방과 활동은 목록 자리를 나눠 쓴다 — 바꾸거나 같은 탭을 또 누르면 맨 위부터다.
    final top = to == HubTab.rooms || to == HubTab.activity;
    if (top && _hubScroll.hasClients) _hubScroll.jumpTo(0);
    if (to == _tab) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => _tab = to);
  }

  /// 위쪽 상태 알약 — 활동의 그 묶음까지 간다.
  Future<void> _goToGroup(ActivityState state) async {
    final glide = Look.still(context) ? Duration.zero : const Duration(milliseconds: 320);
    _setTab(HubTab.activity);
    await WidgetsBinding.instance.endOfFrame;
    final spot = _groupSpots[state]!.currentContext;
    if (spot == null || !spot.mounted) return;
    await Scrollable.ensureVisible(spot, duration: glide, curve: Curves.easeOutCubic);
  }

  List<ActivityGroup> _groups() => widget.offline
      ? const []
      : activityGroups(
          _model.visible,
          notes: _model.notes,
          hidden: _model.view.hidden,
          now: DateTime.now(),
          approvalLine: _approvalLine,
        );

  /// 방·활동 화면 — 머리줄(기기 이름 · 찾기 · 쪽지)과 목록.
  Widget _roomsPage(BuildContext context, ThemeData theme) {
    final visible = _model.visible;
    final one = visible.length == 1 && visible.single.online ? visible.single : null;
    return Scaffold(
      backgroundColor: Colors.transparent,
      appBar: tabAppBar(
        context,
        title: HubTitle(
          model: _model,
          onShape: (shape) {
            _setTab(HubTab.rooms);
            unawaited(_model.setView(_model.view.copyWith(shape: shape)));
          },
          onOrder: () => HubOrderSheet.show(context, _model),
          onNewRoom: one == null ? null : () => _newRoom(one),
          onTools: one == null
              ? null
              : () => openDesktopTools(context, server: widget.server, machine: one.route, title: _deviceName(one)),
        ),
        actions: [
          BarButton(
            key: const Key('hub-search'),
            tooltip: '찾기',
            onPressed: () => unawaited(showPalette(context)),
            icon: Icon(Glyphs.search),
          ),
          // 종 = 사람에게 간 알림(고를 것·끝냄)의 기록. 배지는 안 읽은 쪽지 수(2026-09-08 지시 — 전엔 기다리는 학생 수만 세고
          // 눌러도 아무것도 없었다). 끊긴 허브엔 데스크톱이 받아야 하는 쪽지를 달지 않는다.
          if (!widget.offline)
            BarButton(
              tooltip: '캐릭터 쪽지',
              onPressed: () => NotesSheet.show(context, model: _model, server: widget.server, onOpen: _open),
              icon: AnimatedSwitcher(
                duration: const Duration(milliseconds: 280),
                transitionBuilder: (child, anim) => ScaleTransition(
                  scale: CurvedAnimation(parent: anim, curve: Curves.easeOutBack),
                  child: child,
                ),
                child: _model.unread > 0
                    ? Badge.count(
                        key: ValueKey(_model.unread),
                        count: _model.unread,
                        backgroundColor: StatusStyle.attention,
                        textColor: Colors.white,
                        child: Icon(Glyphs.notifications_rounded),
                      )
                    : Icon(Glyphs.notifications_outlined, key: const ValueKey(0)),
              ),
            ),
        ],
      ),
      body: Stack(
        fit: StackFit.expand,
        children: [
          WeatherScene(
            child: Listener(
              onPointerDown: _devicePointerEvent,
              onPointerMove: _devicePointerEvent,
              onPointerUp: _devicePointerEvent,
              onPointerCancel: _devicePointerEvent,
              child: _body(theme),
            ),
          ),
          // 지난번 목록을 먼저 그렸다 — 새 목록이 닿을 때까지 위에 얇게 「확인 중」.
          if (_model.showingCached) const Positioned(top: 0, left: 0, right: 0, child: TwinBar()),
          if (_manipulating) const Positioned(top: 0, left: 0, right: 0, child: LinearProgressIndicator()),
        ],
      ),
    );
  }

  String _deviceName(HubSection s) =>
      machineName(s.machine ?? _model.rootName ?? '이 기계', route: s.route, local: s.machine == null);

  /// 그 칸에서 열린 원격 승인 요청의 한 줄 — 활동 줄의 물음 미리보기.
  String? _approvalLine(Pane p) {
    final center = ApprovalCenter.instance;
    for (final a in center.pending) {
      if (!a.isSecret && center.fromPane(a, pane: p.id, machine: p.machine)) return a.headline;
    }
    return null;
  }

  Widget _body(ThemeData theme) {
    final sections = _model.visible;
    final shape = _model.view.shape;
    final groups = _groups();
    final alone = sections.length == 1 ? sections.single : null;
    final children = <Widget>[
      if (sections.isNotEmpty)
        HubTally(
          groups: groups,
          onTap: (state) => unawaited(_goToGroup(state)),
          offline: alone == null || alone.online ? null : _seenLabel(alone),
          add: alone != null && alone.online ? _addRoom(alone) : null,
        ),
    ];
    if (_model.view.hidden.isNotEmpty && !_activity) {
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
    if (_activity && !widget.offline && sections.isNotEmpty) {
      children.add(ActivityBoard(
        server: widget.server,
        groups: groups,
        spots: _groupSpots,
        deviceName: _deviceName,
        onOpen: _tapPane,
        onBack: () => _setActivity(false),
      ));
    } else {
      for (final s in sections) {
        children.add(_deviceBlock(s, sections, _sectionParts(s, theme, shape)));
      }
    }
    // 당기면 쌍둥이가 내려온다 — 머티리얼 빙글이 대신(design.md 「쌍둥이 결」).
    return CustomScrollView(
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
            hubListBottom(actionDock: _actionDock),
          ),
          sliver: SliverList.list(children: children),
        ),
      ],
    );
  }
  /// 「끊김 · 15:32」. 앱을 켜고 아직 데스크톱을 확인하는 중이면 끊겼다고 단정하지 않는다.
  String _seenLabel(HubSection s) {
    final checking = widget.offline && widget.connection?.phase == ConnectionPhase.checking;
    return '${checking ? '확인 중' : '끊김'} · ${lastSeenLabel(s.seenAt)}';
  }

  /// 새 방 — 데스크톱이 창을 돌려줄 때까지 몇 초 걸려, 그동안 「+」를 돌려 두 번 누르지 않게 한다.
  Widget _addRoom(HubSection s) {
    final making = newRoomBusy.value.contains(s.route ?? '');
    return IconButton(
      key: making ? const ValueKey('hub-add-busy') : null,
      tooltip: making ? '새 방을 만드는 중' : '새 방',
      onPressed: making ? null : () => _newRoom(s),
      icon: making && !Look.still(context)
          ? const SizedBox.square(dimension: Look.iconSize, child: CircularProgressIndicator.adaptive(strokeWidth: 2))
          : Icon(Glyphs.add, color: making ? null : Theme.of(context).colorScheme.onSurfaceVariant),
    );
  }

  /// 기기 하나 — 머리글·디스크 경고·방 묶음. 접혔으면 머리글까지만.
  List<Widget> _sectionParts(HubSection s, ThemeData theme, HubShape shape) {
    final parts = <Widget>[];
    final title = s.machine ?? _model.rootName ?? '이 기계';
    final tint = machineColor(title, local: s.machine == null);
    final icon = machineIcon(title);
    // 한 기기만 보면 그 이름이 맨 위에 서 있다 — 머리를 또 두지 않고, 접을 손잡이가 없으니 접힌 채로 두지도 않는다.
    final alone = _model.visible.length == 1;
    final folded = !alone && _model.view.isFolded(s.machine);
    final name = _deviceName(s);
    final making = newRoomBusy.value.contains(s.route ?? '');
    if (!alone) {
      _SectionHeader header({bool bare = false}) => _SectionHeader(
        title: name,
        icon: icon,
        color: tint,
        online: s.online,
        status: s.online ? null : _seenLabel(s),
        folded: folded,
        bare: bare,
        onTap: bare ? null : () => _model.toggleFold(s),
        add: s.online && !bare ? _addRoom(s) : null,
        onScreen: s.online && !bare
            ? () => openDesktopTools(context, server: widget.server, machine: s.route, title: name)
            : null,
      );
      parts.add(_dragDevice(s, header(), header(bare: true)));
    }
    final disk = s.online ? _model.diskOf(s.machine == null ? null : s.route) : null;
    if (disk != null) parts.add(_DiskWarning(disk: disk));
    if (folded) return parts;
    if (s.online && s.rooms.isEmpty) {
      parts.add(
        TwinsNotice(
          text: '아직 캐릭터가 없어요',
          action: FilledButton.icon(
            onPressed: making ? null : () => _newRoom(s),
            icon: Icon(Glyphs.add, size: Look.iconSize),
            label: const Text('새 방'),
          ),
        ),
      );
    }
    // 아이패드·가로 화면에선 방 상자가 여러 열로 선다 — 한 방이 화면 폭을 다 먹으면
    // 한 칸짜리 방의 지도가 화면 반을 차지한다.
    final rooms = <Widget>[];
    for (final (roomIndex, sourceRoom) in _model.orderedRooms(s).indexed) {
      final roomFolded = _model.view.isRoomFolded(s.layoutKey, sourceRoom.layoutKey);
      final room = sourceRoom.visible(_model.view.hidden);
      if (room.panes.isEmpty && sourceRoom.panes.isNotEmpty) continue;
      final inside = <Widget>[
        _RoomHeader(
          title: room.title,
          icon: icon,
          color: tint,
          folded: roomFolded,
          onFold: () => _model.toggleRoomFold(s, sourceRoom),
          onMenu: s.online ? () => _roomSheet(s, sourceRoom) : () => explainOffline(context, '방을 고칠'),
        ),
      ];
      final hasMap = !roomFolded && room.rects.isNotEmpty && shape == HubShape.map;
      if (hasMap) {
        inside.add(
          _MiniMap(
            server: widget.server,
            room: room,
            // 끊긴 방은 끌기·고르기 없이 누르면 저장한 대화 — 닿지 않는 기기에 화면을 열지 않는다.
            onOpen: !s.online ? _openFrozen : _tapPane,
            wrapPane: s.online ? (p, child) => _wrapPane(p, child, online: true) : null,
            onSubagents: _showSubagents,
          ),
        );
      }
      // 「지도만」이라도 지도를 못 그리는 방(옛 서버)은 목록으로 — 학생이 사라지면 안 된다.
      if (!roomFolded && !(shape == HubShape.map && hasMap)) {
        for (final (i, p) in room.panes.indexed) {
          inside.add(
            Appear(
              key: ValueKey('tile-${p.machine}-${p.id}'),
              delayIndex: i,
              child: s.online
                  ? _wrapPane(p, _PaneTile(server: widget.server, pane: p, onTap: () => _tapPane(p)), online: true)
                  : _PaneTile(server: widget.server, pane: p, online: false, onTap: () => _openFrozen(p)),
            ),
          );
        }
      }
      final content = Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: inside,
      );
      rooms.add(
        _RoomBox(
          key: ValueKey((s.layoutKey, sourceRoom.layoutKey)),
          spot: _roomKeys.putIfAbsent((s.layoutKey, roomIndex), GlobalKey.new),
          child: roomFolded ? content : WeatherCard(
            id: 'room:${s.machine ?? ''}|${room.title}',
            mood: moodOf(
              room.panes.map(
                (p) => weatherMood(StatusStyle.of(p, theme.colorScheme).mood),
              ),
            ),
            child: content,
          ),
        ),
      );
    }
    // 웹 터미널·도구가 연 셸은 데스크톱 방 밖에 산다 — 첫 방에 섞으면 정체 모를 「셸」로 보인다.
    final webShells = s.webShells.where((p) => !_model.view.hidden.contains(p.viewKey)).toList();
    if (webShells.isNotEmpty) {
      rooms.add(
        _RoomBox(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _RoomHeader(
                title: '창 밖 셸 · 데스크톱 창에 없는 셸',
                icon: icon,
                color: tint,
              ),
              for (final (i, p) in webShells.indexed)
                Appear(
                  key: ValueKey('web-${p.machine}-${p.id}'),
                  delayIndex: i,
                  child: _PaneTile(
                    server: widget.server,
                    pane: p,
                    onTap: s.online ? () => _open(p) : () => _openFrozen(p),
                  ),
                ),
            ],
          ),
        ),
      );
    }
    if (rooms.isNotEmpty) {
      final board = Masonry(children: rooms);
      parts.add(s.online ? board : Opacity(key: ValueKey('stale-${s.route ?? ''}'), opacity: Look.staleFade, child: board));
    }
    return parts;
  }
}

/// 기기 머리글 — 기기색 물 동그라미 안 아이콘 · 이름(16/600) · 「기준 기기 · N명」 두 줄과 그 아래 기기색 2px 알약 선.
/// 데스크톱 사이드바 기기 머리(기기색 아이콘 + 굵은 이름 + 사정 한 줄)와 같은 모양이고, 선이 기기 경계다 — 흐린 묶음
/// 제목 한 줄로는 어디서 다른 기기 학생이 시작하는지 안 보였다(2026-10-01 지적). 기준 기기 칸도 같은 머리를 단다.
/// 기기 머리 밑 디스크 경고 — 문턱 아래(주의색)·곧 멈출 만큼(위험색). 캐시·앱 데이터는 지우지 않고 큰 곳만 알린다.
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

/// 기기 머리 — 여러 기기를 함께 볼 때만 선다. 기기색 아이콘 · 이름 · (끊겼으면) 마지막으로 본 때 · 새 방 · PC 기능.
class _SectionHeader extends StatelessWidget {
  const _SectionHeader({
    required this.title,
    required this.icon,
    required this.color,
    this.online = true,
    this.status,
    this.folded = false,
    this.onTap,
    this.add,
    this.onScreen,
    this.bare = false,
  });

  /// 끌 때 손가락을 따라오는 고스트 — 바깥 여백·누름 없이 머리 모양만.
  final bool bare;

  final String title;
  final IconData icon;

  /// 그 기기의 색 — 데스크톱 설정 「기기 색」 그대로.
  final Color color;
  final bool online;
  final String? status;
  final bool folded;

  /// 머리글 자체를 누르면 접고 편다. 「새 방」 단추는 자기 탭을 먼저 먹는다.
  final VoidCallback? onTap;

  /// 「새 방」 — 안 닿는 기계엔 안 단다.
  final Widget? add;

  /// PC 기능 — 안 닿는 기계엔 안 단다.
  final VoidCallback? onScreen;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final dim = scheme.onSurfaceVariant;
    final face = ConstrainedBox(
      constraints: const BoxConstraints(minHeight: Look.settingRow - 8),
      child: Row(
        children: [
          Icon(icon, size: Look.iconSize, color: machineInk(online ? color : scheme.outline, scheme.surface)),
          const SizedBox(width: 9),
          Expanded(
            child: Row(
              children: [
                Flexible(
                  child: Text(title, style: theme.textTheme.titleMedium, maxLines: 1, overflow: TextOverflow.ellipsis),
                ),
                const SizedBox(width: 5),
                _FoldMark(folded: folded),
                if (status case final status?) ...[
                  const SizedBox(width: 6),
                  Flexible(
                    child: Text(
                      status,
                      style: theme.textTheme.bodySmall?.copyWith(color: status.startsWith('끊김') ? scheme.error : dim),
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                ],
              ],
            ),
          ),
          ?add,
          if (onScreen != null)
            IconButton(tooltip: 'PC 기능', onPressed: onScreen, icon: Icon(Glyphs.more_horiz, color: dim)),
        ],
      ),
    );
    if (bare) return face;
    return Padding(
      padding: EdgeInsets.only(top: 6, bottom: folded ? 0 : 4),
      child: InkWell(onTap: onTap, borderRadius: Look.corners, child: face),
    );
  }
}

/// 접고 펴는 머리의 작은 화살 — 이름 바로 뒤에 선다.
class _FoldMark extends StatelessWidget {
  const _FoldMark({required this.folded});

  final bool folded;

  @override
  Widget build(BuildContext context) => AnimatedRotation(
    turns: folded ? -0.25 : 0,
    duration: Look.still(context) ? Duration.zero : const Duration(milliseconds: 160),
    child: Icon(Glyphs.expand_more, size: 15, color: Theme.of(context).colorScheme.onSurfaceVariant),
  );
}

/// 방 하나 = 둥근 판 하나(쌍둥이 결). 날씨 유리가 판 모서리 밖으로 안 나가게 같은 모서리로 자른다.
class _RoomBox extends StatelessWidget {
  const _RoomBox({super.key, required this.child, this.spot});

  final Widget child;

  /// 찾기 판이 이 방까지 굴릴 때 잡는 자리.
  final GlobalKey? spot;

  @override
  Widget build(BuildContext context) => Container(
    key: spot,
    margin: const EdgeInsets.only(bottom: Look.cardGap),
    decoration: TwinTone.of(context).cardBox(),
    child: ClipRRect(borderRadius: Look.cardCorners, child: child),
  );
}

/// 방 제목 줄 44 — 기기색 아이콘 · 방 이름 15/600 · 경로 13 흐림. 서버는 「이름 · 경로」 한 줄로 준다.
/// 아이콘은 머리글이 화면 위로 지나간 뒤에도 어느 기기 방인지 말한다.
class _RoomHeader extends StatelessWidget {
  const _RoomHeader({
    required this.title,
    required this.icon,
    required this.color,
    this.onMenu,
    this.onFold,
    this.folded = false,
  });

  final String title;
  final IconData icon;
  final Color color;

  /// 방 메뉴(pane 추가·이름·닫기). 안 닿는 기계엔 안 단다.
  final VoidCallback? onMenu;
  final VoidCallback? onFold;
  final bool folded;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final cut = title.indexOf(' · ');
    final name = cut < 0 ? title : title.substring(0, cut);
    final path = cut < 0 ? '' : title.substring(cut + 3);
    return SizedBox(
      height: Look.roomHeadH,
      child: Row(
        children: [
          Expanded(
            child: Tooltip(
              message: folded ? '방 펼치기' : '방 접기',
              child: InkWell(
                onTap: onFold,
                child: Padding(
                  padding: const EdgeInsets.only(left: Look.cardPad),
                  child: Row(
                    children: [
                      Icon(icon, size: Look.iconSize, color: machineInk(color, TwinTone.of(context).card)),
                      const SizedBox(width: 8),
                      Flexible(child: Text(name, style: theme.textTheme.titleSmall, maxLines: 1, overflow: TextOverflow.ellipsis)),
                      const SizedBox(width: 5),
                      if (onFold != null) _FoldMark(folded: folded),
                      if (path.isNotEmpty) ...[
                        const SizedBox(width: 8),
                        Flexible(
                          child: Text(
                            path,
                            style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ),
          ),
          if (onMenu != null)
            IconButton(
              tooltip: '방 메뉴',
              onPressed: onMenu,
              icon: Icon(Glyphs.more_horiz, color: theme.colorScheme.onSurfaceVariant),
            ),
          const SizedBox(width: 4),
        ],
      ),
    );
  }
}

/// 데스크톱 창을 축소한 지도 — 방 안에서 누가 어디에 어떤 크기로 앉아 있는지.
/// 칸을 누르면 목록의 타일과 같은 화면으로 간다.
class _MiniMap extends StatelessWidget {
  const _MiniMap({
    required this.server,
    required this.room,
    this.onOpen,
    this.wrapPane,
    this.onSubagents,
  });

  final Server server;
  final HubRoom room;
  final void Function(Pane)? onOpen;

  final Widget Function(Pane, Widget)? wrapPane;
  final void Function(Pane)? onSubagents;

  static const _gap = 1.5;

  /// 흔한 데스크톱 창 모양. 서버가 비율을 안 주면 이걸로.
  static const _defaultAspect = 16 / 10;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final hidden = room.unplaced;
    final undocked = room.undocked;
    return Padding(
      padding: const EdgeInsets.fromLTRB(Look.cardGap, 0, Look.cardGap, Look.cardGap),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          // 지도가 첫 화면을 먹으면 학생 줄이 화면 절반 아래로 밀린다(475pt) — 높이에 상한.
          LayoutBuilder(
            builder: (context, box) => SizedBox(
              height: math.min(
                box.maxWidth / (room.aspect ?? _defaultAspect).clamp(1.0, 3.2),
                Look.isPad(context) ? Look.mapMaxPad : Look.mapMaxPhone,
              ),
              child: _board(scheme),
            ),
          ),
          for (final pane in room.panes.where((p) => p.hasRunningSubagents))
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: Material(
                color: StatusStyle.success.withValues(alpha: .08),
                shape: RoundedRectangleBorder(borderRadius: Look.corners,
                  side: const BorderSide(color: StatusStyle.success)),
                child: ListTile(
                  key: ValueKey('subagents-${pane.viewKey}'),
                  dense: true,
                  leading: Icon(Glyphs.account_tree_outlined, color: StatusStyle.successText(scheme)),
                  title: Text('${pane.rowTitle} · 하위 작업 ${pane.subagents.length}개'),
                  subtitle: Text(pane.subagents.take(2).join('\n'), maxLines: 3, overflow: TextOverflow.ellipsis),
                  onTap: () => onSubagents?.call(pane),
                ),
              ),
            ),
          if (hidden.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(2, 6, 2, 0),
              child: Row(
                children: [
                  Text(
                    '탭 안',
                    style: Theme.of(context).textTheme.labelSmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: _MiniTabRow(
                      server: server,
                      tabs: hidden,
                      active: null,
                      size: 24,
                      onOpen: onOpen,
                      wrapPane: wrapPane,
                      marks: true,
                    ),
                  ),
                ],
              ),
            ),
          // 별도 OS 창으로 뗀 학생 — 데스크톱 배치도의 점선 칸과 같은 말(점선 테).
          if (undocked.isNotEmpty)
            Padding(
              padding: const EdgeInsets.fromLTRB(2, 6, 2, 0),
              child: Row(
                children: [
                  Icon(Glyphs.open_in_new, size: 11, color: scheme.onSurfaceVariant),
                  const SizedBox(width: 3),
                  Text(
                    '별도창',
                    style: Theme.of(context).textTheme.labelSmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Expanded(
                    child: _MiniTabRow(
                      server: server,
                      tabs: undocked,
                      active: null,
                      size: 24,
                      onOpen: onOpen,
                      wrapPane: wrapPane,
                      marks: true,
                      dashed: true,
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  Widget _board(ColorScheme scheme) {
    return Container(
      decoration: BoxDecoration(
        color: _boardFill(scheme),
        borderRadius: Look.corners,
      ),
      clipBehavior: Clip.antiAlias,
      child: LayoutBuilder(
        builder: (context, box) {
          final w = box.maxWidth;
          final h = box.maxHeight;
          return Stack(
            children: [
              for (final r in room.rects)
                Positioned(
                  left: r.x / 100 * w + _gap,
                  top: r.y / 100 * h + _gap,
                  width: math.max(0, r.w / 100 * w - _gap * 2),
                  height: math.max(0, r.h / 100 * h - _gap * 2),
                  child: _MiniCell(
                    server: server,
                    pane: room.paneOf(r.surface),
                    // 탭이 둘 이상이면 그 자리의 학생 전부 — 칸 하나에 탭 줄로.
                    tabs: [for (final t in r.tabs) room.paneOf(t)],
                    tabActive: r.tabActive,
                    onOpen: onOpen,
                    wrapPane: wrapPane,
                  ),
                ),
            ],
          );
        },
      ),
    );
  }
}

Color _boardFill(ColorScheme scheme) => scheme.surfaceContainerHighest.withValues(alpha: 0.5);

class _MiniCell extends StatefulWidget {
  const _MiniCell({
    required this.server,
    required this.pane,
    this.tabs = const [],
    this.tabActive,
    this.onOpen,
    this.wrapPane,
  });

  final Server server;
  final Pane? pane;

  /// 이 자리의 탭들(순서대로). 데스크톱 pane 머리의 탭 줄과 같은 것 — 탭 안에 있는
  /// 학생도 지도에 보여야 한다(2026-09-08 지시). 빈 목록이면 탭이 하나다.
  final List<Pane?> tabs;
  final int? tabActive;
  final void Function(Pane)? onOpen;
  final Widget Function(Pane, Widget)? wrapPane;

  @override
  State<_MiniCell> createState() => _MiniCellState();
}

/// 탭이 여럿인 칸은 좌우로 넘겨 본다 — 탭마다 작은 얼굴을 줄 세우면 손가락으로 못
/// 집는다(2026-09-08 지적 「터치하기 너무 작잖아」). 한 번에 한 학생, 밑에 점으로 몇째인지.
/// 넘기면 새 학생이 아래에서 올라온다.
class _MiniCellState extends State<_MiniCell> {
  late int _page = _initialPage;

  int get _initialPage {
    final a = widget.tabActive;
    return a != null && a >= 0 && a < widget.tabs.length ? a : 0;
  }

  @override
  void didUpdateWidget(_MiniCell old) {
    super.didUpdateWidget(old);
    // 데스크톱에서 앞 탭이 바뀌면 따라간다 — 손으로 넘겨 둔 자리는 그때만 밀린다.
    if (old.tabActive != widget.tabActive ||
        old.tabs.length != widget.tabs.length) {
      _page = _initialPage;
    }
  }

  void _flip(int dir) {
    final n = widget.tabs.length;
    if (n < 2) return;
    setState(() => _page = (_page + dir + n) % n);
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final tabs = widget.tabs;
    final tabbed = tabs.length > 1;
    // 넘겨서 보고 있는 탭이 이 칸의 얼굴 — 자리 pane 은 대개 첫 탭이라, 그대로 두면
    // 뒤에 숨은 학생이 지도에 안 나온다.
    final shown = tabbed && _page < tabs.length ? tabs[_page] : null;
    final p = shown ?? widget.pane;
    final accent = p == null
        ? scheme.outline
        : (parseHexColor(p.color) ?? scheme.primary);
    final busy = p?.isBusy ?? false;
    final childrenRunning = p?.hasRunningSubagents ?? false;
    // 뒤에서 도는 중은 이 학생의 백그라운드 일이거나, 같은 칸 뒤 탭의 학생이 일하는 중이다(데스크톱 `bg_tab_busy`).
    final signal = p == null ? null : paneSignalOf(
      p,
      unseen: UnseenDone.of(context, p),
      behindTab: tabs.any((t) => t != null && t.id != p.id && t.isBusy),
    );
    // 칸 바탕은 학생색, 테두리는 상태 — 「누구」와 「어떤 상태」를 다른 채널로.
    final fill = accent.withValues(alpha: 0.12);
    return LayoutBuilder(
      builder: (context, box) {
        final ch = box.maxHeight;
        // 넉넉한 칸은 두 줄 — 위에 캐릭터와 상태(그림 · 낱말), 아래에 칸 폭을 다 쓰는 이름. 데스크톱 배치도 칸
        // (`sidebar_map::layout`)과 같은 짜임이다.
        final roomy = p != null && box.maxWidth >= 64 && ch >= 50;
        final dots = tabbed && ch >= 36;
        final face = roomy ? 28.0 : math.min((ch - (dots ? 8 : 0)) * 0.55, 30.0);
        final mark = p == null ? null : CellMark.of(p, signal);
        Widget portrait(Pane q) {
          final still = StudentFace.of(q, server: widget.server, size: face);
          // 하는 중인 학생은 데스크톱 배치도 칸처럼 얼굴과 같은 상자에서 걷고, 내 차례·끝남은 몸짓으로 선다. 몸짓은
          // 전신이라 얼굴 상자보다 조금 크게 그리되 자리는 얼굴 그대로 쥔다.
          if (busy) return walkingFace(still, working: true, server: widget.server, pane: q, size: face);
          final motion = signal?.pose;
          if (motion == null) return still;
          return posingFace(still, motion: motion, server: widget.server, pane: q, size: face * 1.12);
        }
        Widget student(Pane? q) {
          if (q != null && roomy) {
            return Padding(
              padding: EdgeInsets.fromLTRB(8, 0, 4, dots ? 6 : 0),
              child: Column(
                mainAxisAlignment: MainAxisAlignment.center,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(children: [
                    // 몸짓은 얼굴 상자보다 조금 커도 자리는 얼굴 그대로 쥔다 — 이름 줄이 칸마다 오르내리지 않게.
                    SizedBox.square(
                      dimension: face,
                      child: OverflowBox(maxWidth: face * 1.2, maxHeight: face * 1.2, child: portrait(q)),
                    ),
                    const SizedBox(width: 6),
                    if (mark != null) Expanded(child: mark),
                  ]),
                  const SizedBox(height: 4),
                  Text(
                    q.mapTitle,
                    style: Theme.of(context).textTheme.labelSmall?.copyWith(color: scheme.onSurface),
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                  ),
                ],
              ),
            );
          }
          if (face < 14) return const SizedBox.shrink();
          return Center(
            child: Padding(
              padding: EdgeInsets.only(bottom: dots ? 8 : 0),
              // 학생이 안 앉은 칸(맨 셸)도 빈 상자로 두지 않는다 — 깨진 칸으로 읽힌다(2026-09-08 폰 실물 점검).
              child: q == null
                  ? Icon(Glyphs.terminal, size: face * 0.6, color: scheme.outline.withValues(alpha: 0.7))
                  : portrait(q),
            ),
          );
        }
        final front = AnimatedContainer(
          duration: const Duration(milliseconds: 300),
          curve: Curves.easeOut,
          decoration: BoxDecoration(
            color: fill,
            borderRadius: Look.smallCorners,
          ),
          clipBehavior: Clip.antiAlias,
          child: Material(
            color: Colors.transparent,
            child: InkWell(
              onTap: p == null || widget.onOpen == null
                  ? null
                  : () => widget.onOpen!(p),
              child: Stack(
                children: [
                  // 넘길 때 새 학생이 아래에서 올라온다 — 카드가 위로 올라오는 느낌
                  // (2026-09-08 지시).
                  AnimatedSwitcher(
                    duration: const Duration(milliseconds: 260),
                    switchInCurve: Curves.easeOutCubic,
                    switchOutCurve: Curves.easeIn,
                    transitionBuilder: (child, anim) => FadeTransition(
                      opacity: anim,
                      child: SlideTransition(
                        position: Tween(
                          begin: const Offset(0, 0.35),
                          end: Offset.zero,
                        ).animate(anim),
                        child: child,
                      ),
                    ),
                    child: KeyedSubtree(
                      key: ValueKey('face-${p?.id ?? 'shell'}'),
                      child: student(p),
                    ),
                  ),
                  if (dots)
                    Positioned(
                      left: 0,
                      right: 0,
                      bottom: 3,
                      child: Row(
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                          for (var i = 0; i < tabs.length; i++)
                            Container(
                              width: i == _page ? 6 : 4,
                              height: 4,
                              margin: const EdgeInsets.symmetric(
                                horizontal: 1.5,
                              ),
                              decoration: BoxDecoration(
                                color: i == _page
                                    ? scheme.onSurface
                                    : scheme.onSurface.withValues(alpha: 0.3),
                                borderRadius: BorderRadius.circular(2),
                              ),
                            ),
                        ],
                      ),
                    ),
                  if (!roomy && mark != null && ch >= 32)
                    Positioned(top: 4, right: 4, child: IgnorePointer(child: mark.iconOnly())),
                  if (childrenRunning && ch >= 32)
                    Positioned(top: 3, right: 3, child: IgnorePointer(child: Semantics(
                      label: '서브에이전트 ${p!.subagents.length}개 실행 중',
                      child: Container(
                        key: ValueKey('subagent-badge-${p.viewKey}'),
                        padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 1),
                        decoration: BoxDecoration(color: scheme.surface, borderRadius: BorderRadius.circular(6)),
                        child: Text('${p.subagents.length}', style: TextStyle(
                          fontSize: 12, fontWeight: FontWeight.w600, color: scheme.primary)),
                      ),
                    ))),
                ],
              ),
            ),
          ),
        );
        final cell = p != null && widget.wrapPane != null
            ? WorkWeather(
                key: ValueKey(p.viewKey),
                id: p.viewKey,
                phase: signal == PaneSignal.behind ? IndicatorPhase.background : paneIndicatorPhase(p),
                doneUntilMs: p.doneUntilMs,
                radius: Look.smallCorners,
                child: front,
              )
            : front;
        final framed = SignalFrame(signal: signal, radius: Look.radiusSm, percent: p?.compactPct, child: cell);
        Widget wrap(Widget child) => p == null ? child : widget.wrapPane?.call(p, child) ?? child;
        if (!tabbed) return wrap(framed);
        // 좌우로 쓸면 다음·이전 탭. 겹친 뒷장은 두지 않는다 — 몇째인지는 밑의 점이
        // 말하고, 칸이 작아 덱까지 들어가면 얼굴이 밀린다(2026-09-08 지시).
        return wrap(GestureDetector(
          behavior: HitTestBehavior.opaque,
          onHorizontalDragEnd: (d) {
            final v = d.primaryVelocity ?? 0;
            if (v.abs() < 120) return;
            _flip(v < 0 ? 1 : -1);
          },
          child: framed,
        ));
      },
    );
  }
}

/// 칸 위쪽의 탭 줄 — 탭마다 작은 얼굴, 앞에 나온 탭은 테. 누르면 그 탭이 열린다.
/// 데스크톱 pane 머리의 탭 줄을 지도 크기로 줄인 것.
class _MiniTabRow extends StatelessWidget {
  const _MiniTabRow({
    required this.server,
    required this.tabs,
    required this.active,
    required this.size,
    this.onOpen,
    this.wrapPane,
    this.marks = false,
    this.dashed = false,
  });

  final Server server;
  final List<Pane?> tabs;

  /// 테를 점선으로 — 별도 OS 창에 나가 있는 학생(데스크톱 배치도와 같은 표시).
  final bool dashed;
  final int? active;
  final double size;
  final void Function(Pane)? onOpen;
  final Widget Function(Pane, Widget)? wrapPane;

  /// 테를 상태색으로 — 칸 밖에 홀로 선 줄에선 얼굴만으론 「답 기다림」이 안 보인다.
  final bool marks;

  Color _edge(Pane? p, int i, ColorScheme scheme) {
    if (p?.hasRunningSubagents == true) return StatusStyle.success;
    if (marks && p != null) {
      final st = StatusStyle.of(p, scheme);
      if (st.needsYou) return StatusStyle.attention;
      if (st.live) return st.color;
    }
    return i == active
        ? scheme.onSurface
        : scheme.outline.withValues(alpha: 0.35);
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    Widget wrap(int i, Widget child) => tabs[i] == null ? child : wrapPane?.call(tabs[i]!, child) ?? child;
    return Wrap(
      spacing: 3,
      runSpacing: 3,
      children: [
        for (var i = 0; i < tabs.length; i++)
          Padding(
            padding: const EdgeInsets.only(right: 3),
            child: wrap(i, GestureDetector(
              behavior: HitTestBehavior.opaque,
              onTap: tabs[i] == null || onOpen == null
                  ? null
                  : () => onOpen!(tabs[i]!),
              child: SizedBox(width: 44, height: 44, child: Center(child: Container(
                padding: const EdgeInsets.all(1),
                foregroundDecoration: dashed
                    ? _DashRing(_edge(tabs[i], i, scheme))
                    : null,
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  border: dashed
                      ? null
                      : Border.all(
                          color: _edge(tabs[i], i, scheme),
                          width: i == active || (marks && tabs[i] != null)
                              ? 1.4
                              : 0.8,
                        ),
                ),
                child: tabs[i] == null
                    ? SizedBox(
                        width: size,
                        height: size,
                        child: DecoratedBox(
                          decoration: BoxDecoration(
                            shape: BoxShape.circle,
                            color: scheme.outlineVariant,
                          ),
                        ),
                      )
                    : StudentFace.of(tabs[i]!, server: server, size: size),
              ))),
            )),
          ),
      ],
    );
  }
}

/// 점선 원 테 — 패키지 없이 `Path` 를 잘라 긋는다(3px 긋고 2px 쉼).
class _DashRing extends Decoration {
  const _DashRing(this.color);
  final Color color;

  @override
  BoxPainter createBoxPainter([VoidCallback? onChanged]) =>
      _DashRingPainter(color);
}

class _DashRingPainter extends BoxPainter {
  _DashRingPainter(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Offset offset, ImageConfiguration configuration) {
    final size = configuration.size ?? Size.zero;
    if (size.isEmpty) return;
    final rect = (offset & size).deflate(0.7);
    final ring = Path()..addOval(rect);
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.4;
    const on = 3.0;
    const off = 2.0;
    for (final metric in ring.computeMetrics()) {
      var at = 0.0;
      while (at < metric.length) {
        canvas.drawPath(
          metric.extractPath(at, math.min(at + on, metric.length)),
          paint,
        );
        at += on + off;
      }
    }
  }
}

class _PaneTile extends StatelessWidget {
  const _PaneTile({
    required this.server,
    required this.pane,
    this.onTap,
    this.online = true,
  });

  final Server server;
  final Pane pane;
  final VoidCallback? onTap;
  final bool online;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final st = StatusStyle.of(pane, scheme);
    // 상태는 지도 칸과 같은 테두리가 줄을 두른다. 하는 중은 얼굴 자리에서 걷는다.
    final signal = online ? paneSignalOf(pane, unseen: UnseenDone.of(context, pane)) : null;
    // 글은 세션 이름과 도는 시간뿐 — 데스크톱 사이드바 목록 줄과 같다(2026-10-01). 학생 이름은
    // 얼굴이, 상태는 테두리와 걷는 그림이 말한다.
    final time = st.live && !pane.isCompacting ? elapsedLabel(pane.busySecs) : null;
    final face = StudentFace.of(pane, server: server, size: Look.face);
    final row = InkWell(
      onTap: onTap,
      child: CustomPaint(
        // 줄 사이 선은 글자 시작점부터 — 판 안의 안쪽 선(design.md 「행」).
        painter: InsetLine(scheme.outline, Look.cardPad + Look.face + 12),
        child: Container(
          constraints: const BoxConstraints(minHeight: Look.row2),
          padding: const EdgeInsets.fromLTRB(
            Look.cardPad,
            8,
            Look.cardPad,
            8,
          ),
          child: Row(
            children: [
              Hero(
                tag: 'face-${pane.machine}-${pane.id}',
                child: st.live
                    ? walkingFace(face, working: true, server: server, pane: pane, size: Look.face)
                    : posingFace(face, motion: signal?.pose, server: server, pane: pane, size: Look.face),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Row(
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
                    const SizedBox(height: Look.rowGap),
                    // 둘째 줄 자리는 늘 잡아 둔다 — 일이 시작·끝날 때마다 이름이 위아래로 튀지 않게.
                    SizedBox(
                      height: Look.subLine,
                      child: Row(
                        children: [
                          if (pane.hasRunningSubagents && signal != PaneSignal.behind)
                            Text('하위 작업 ${pane.subagents.length}개', style: theme.textTheme.labelSmall?.copyWith(color: scheme.primary)),
                          if (signal == PaneSignal.trouble)
                            Expanded(child: Text(pane.error!, maxLines: 1, overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.labelSmall?.copyWith(color: scheme.error)))
                          else if (CellMark.of(pane, signal) case final mark?
                              when signal != null && signal != PaneSignal.compacting)
                            Expanded(child: mark)
                          else
                            const Spacer(),
                          if (pane.isCompacting && pane.compactPct != null)
                            Text('${pane.compactPct}%', style: theme.textTheme.bodySmall?.copyWith(
                              color: scheme.primary, fontWeight: FontWeight.w600)),
                          if (time != null) ...[
                            const SizedBox(width: 6),
                            Text(
                              time,
                              style: elapsedStyle(pane.busySecs!, theme),
                            ),
                          ],
                        ],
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
    return WorkWeather(
      id: pane.viewKey,
      phase: online ? paneIndicatorPhase(pane) : null,
      doneUntilMs: pane.doneUntilMs,
      radius: Look.smallCorners,
      child: SignalFrame(
        signal: signal,
        radius: Look.radius,
        percent: pane.compactPct,
        fill: false,
        inset: const EdgeInsets.symmetric(horizontal: 5, vertical: 3),
        child: row,
      ),
    );
  }
}
