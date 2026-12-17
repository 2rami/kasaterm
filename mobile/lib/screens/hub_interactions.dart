part of 'hub.dart';

mixin HubInteractions on State<HubScreen> {
  HubModel get hubModel;
  Future<void> _paneSheet(HubSection section, HubRoom room, Pane pane);
  void _open(Pane pane);

  final _chosen = <String>{};
  HubDragData? _dragData;
  bool _manipulating = false;
  final _hubScroll = ScrollController();
  final _scrollViewport = GlobalKey();
  Timer? _edgeScroll;
  Offset? _dragPoint;

  /// 머리글을 꾹 눌러 끄는 기기 묶음과 놓일 틈. 틈이 null 이면 제자리다.
  String? _deviceDrag;
  int? _deviceSlot;

  /// 끄는 손가락. 기기 묶음 끌기의 움직임·놓기는 이 손가락만 따른다.
  int? _pressPointer;
  int? _devicePointer;
  final _deviceBlocks = <String, GlobalKey>{};

  List<Pane> get _allHubPanes => [
    for (final section in hubModel.sections) ...[
      for (final room in section.rooms) ...room.panes,
      ...section.webShells,
    ],
  ];
  List<Pane> get _chosenPanes =>
      _allHubPanes.where((p) => _chosen.contains(p.viewKey)).toList();

  @override
  void dispose() {
    _edgeScroll?.cancel();
    _hubScroll.dispose();
    super.dispose();
  }

  void _notice(String text) {
    if (mounted) {
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(text)));
    }
  }

  void _actionNotice(SnackBar notice) {
    final messenger = ScaffoldMessenger.of(context);
    messenger.clearSnackBars();
    messenger.showSnackBar(notice);
  }

  void _tapPane(Pane pane) {
    if (_manipulating) return;
    if (_chosen.isEmpty) {
      _open(pane);
      return;
    }
    _select([pane], toggle: true);
  }

  void _select(Iterable<Pane> panes, {bool toggle = false}) {
    final current = _chosenPanes;
    final added = panes.toList();
    if (added.isEmpty) return;
    final machine = current.isEmpty
        ? added.first.machine
        : current.first.machine;
    if (added.any((pane) => pane.machine != machine)) {
      _notice('기기 하나씩 골라 주세요.');
      return;
    }
    setState(() {
      for (final pane in added) {
        if (!toggle || !_chosen.remove(pane.viewKey)) _chosen.add(pane.viewKey);
      }
    });
  }

  void _dragStart(HubDragData data) {
    // Floating undo messages otherwise intercept drops on the action dock.
    final messenger = ScaffoldMessenger.of(context);
    messenger.clearSnackBars();
    messenger.removeCurrentSnackBar();
    setState(() => _dragData = data);
    _startEdgeScroll(dock: 156, onAway: _dragEnd);
  }

  /// 끄는 동안 목록 끝에 가까우면 굴린다. [dock] 은 아래에 뜨는 놓기 판 몫이다.
  void _startEdgeScroll({
    required double dock,
    required VoidCallback onAway,
    VoidCallback? onTick,
  }) {
    _dragPoint = null;
    _edgeScroll?.cancel();
    _edgeScroll = Timer.periodic(const Duration(milliseconds: 24), (_) {
      final lifecycle = WidgetsBinding.instance.lifecycleState;
      if (lifecycle != null && lifecycle != AppLifecycleState.resumed) {
        onAway();
        return;
      }
      final point = _dragPoint;
      final box = _scrollViewport.currentContext?.findRenderObject();
      if (point == null || box is! RenderBox || !_hubScroll.hasClients) return;
      final y = box.globalToLocal(point).dy;
      final bottom = box.size.height - dock;
      final step = y < 64
          ? -16.0
          : y > bottom - 56 && y < bottom
          ? 16.0
          : 0.0;
      if (step != 0) {
        final next = (_hubScroll.offset + step).clamp(
          0.0,
          _hubScroll.position.maxScrollExtent,
        );
        if (next != _hubScroll.offset) _hubScroll.jumpTo(next);
      }
      onTick?.call();
    });
  }

  void _dragEnd() {
    _edgeScroll?.cancel();
    _dragPoint = null;
    if (mounted) setState(() => _dragData = null);
  }

  // 끄는 머리글이 스크롤 밖으로 나가 사라지면 Draggable 의 움직임 알림이 끊긴다.
  // 손가락은 허브 전체의 Listener 로 따라가고, 놓기도 거기서 받는다.
  void _devicePointerEvent(PointerEvent event) {
    if (event is PointerDownEvent) _pressPointer = event.pointer;
    if (_deviceDrag == null || event.pointer != _devicePointer) return;
    if (event is PointerCancelEvent) {
      _deviceDragEnd();
      return;
    }
    _dragPoint = event.position;
    if (event is PointerUpEvent) {
      _trackDeviceSlot();
      _deviceDrop();
    }
  }

  void _deviceDragStart(String key) {
    HapticFeedback.mediumImpact();
    setState(() {
      _deviceDrag = key;
      _deviceSlot = null;
    });
    _devicePointer = _pressPointer;
    _startEdgeScroll(dock: 0, onAway: _deviceDragEnd, onTick: _trackDeviceSlot);
  }

  List<String> get _deviceKeys => [
    for (final s in hubModel.visible) s.layoutKey,
  ];

  void _trackDeviceSlot() {
    final point = _dragPoint;
    final moving = _deviceDrag;
    if (point == null || moving == null || !mounted) return;
    final keys = _deviceKeys;
    final slot = hubDeviceSlot([
      for (final k in keys) _deviceSpan(k),
    ], point.dy);
    final shown = hubDeviceReorder(keys, moving, slot) == null ? null : slot;
    if (shown == _deviceSlot) return;
    if (shown != null) HapticFeedback.selectionClick();
    setState(() => _deviceSlot = shown);
  }

  (double, double)? _deviceSpan(String key) {
    final box = _deviceBlocks[key]?.currentContext?.findRenderObject();
    if (box is! RenderBox || !box.attached || !box.hasSize) return null;
    // 스크롤 밖에 붙들려 있는 묶음은 그리기 변환이 0 이라 좌표가 숫자가 아니다.
    final top = box.localToGlobal(Offset.zero).dy;
    if (!top.isFinite) return null;
    return (top, top + box.size.height);
  }

  void _deviceDrop() {
    final moving = _deviceDrag;
    final slot = _deviceSlot;
    _deviceDragEnd();
    if (moving == null || slot == null) return;
    final next = hubDeviceReorder(_deviceKeys, moving, slot);
    if (next == null) return;
    HapticFeedback.lightImpact();
    unawaited(hubModel.orderDevices(next));
  }

  void _deviceDragEnd() {
    _edgeScroll?.cancel();
    _dragPoint = null;
    _devicePointer = null;
    if (mounted && _deviceDrag != null) {
      setState(() {
        _deviceDrag = null;
        _deviceSlot = null;
      });
    }
  }

  /// 기기 머리글 — 묶음이 둘 이상이면 꾹 눌러 끌어 순서를 바꾼다. [ghost] 가 손가락을 따라온다.
  Widget _dragDevice(HubSection section, Widget header, Widget ghost) {
    if (hubModel.visible.length < 2 || _manipulating) return header;
    final scheme = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, box) => LongPressDraggable<HubDeviceDrag>(
        key: ValueKey('hub-device-${section.layoutKey}'),
        data: HubDeviceDrag(section.layoutKey),
        maxSimultaneousDrags: _dragData == null && _chosen.isEmpty ? 1 : 0,
        onDragStarted: () => _deviceDragStart(section.layoutKey),
        onDraggableCanceled: (_, _) => _deviceDrop(),
        feedback: Transform.translate(
          offset: const Offset(-12, 0),
          child: SizedBox(
            width: box.maxWidth + 24,
            child: Padding(
              padding: const EdgeInsets.only(top: Look.groupGap - 8),
              child: Opacity(
                opacity: .78,
                child: Material(
                  elevation: 8,
                  color: scheme.surfaceContainerHigh,
                  borderRadius: Look.corners,
                  child: Padding(
                    padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
                    child: ghost,
                  ),
                ),
              ),
            ),
          ),
        ),
        child: header,
      ),
    );
  }

  /// 기기 하나의 머리글·디스크 경고·방 묶음. 끄는 동안 원래 자리 점선 테두리와 놓일 틈의 점선을 얹는다.
  Widget _deviceBlock(
    HubSection section,
    List<HubSection> order,
    List<Widget> parts,
  ) {
    final index = order.indexOf(section);
    final slot = _deviceSlot;
    final origin = _deviceDrag == section.layoutKey;
    return CustomPaint(
      key: _deviceBlocks.putIfAbsent(section.layoutKey, GlobalKey.new),
      foregroundPainter: _deviceDrag == null
          ? null
          : HubDeviceMarks(
              color: Theme.of(context).colorScheme.primary,
              origin: origin,
              lineAbove: slot == index,
              lineBelow: slot == order.length && index == order.length - 1,
            ),
      // 끄는 동안에도 같은 모양의 나무를 지켜야 끌고 있는 머리글이 다시 만들어지지 않는다.
      child: Opacity(
        opacity: origin ? .35 : 1,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: parts,
        ),
      ),
    );
  }

  Future<void> _showPaneMenu(Pane pane) async {
    for (final section in hubModel.sections) {
      for (final room in section.rooms) {
        if (room.panes.any((p) => p.viewKey == pane.viewKey)) {
          await _paneSheet(section, room, pane);
          return;
        }
      }
    }
  }

  Widget _wrapPane(Pane pane, Widget child, {required bool online}) {
    final data = HubDragData(
      _chosen.contains(pane.viewKey) ? _chosenPanes : [pane],
    );
    return HubDropDestination(
      key: ValueKey('hub-destination-${pane.viewKey}'),
      target: pane,
      enabled: online && !_manipulating,
      onDrop: _movePanes,
      child: HubDragItem(
        key: ValueKey('hub-drag-${pane.viewKey}'),
        server: widget.server,
        pane: pane,
        data: data,
        selected: _chosen.contains(pane.viewKey),
        enabled: !_manipulating,
        onStart: _dragStart,
        onUpdate: (point) => _dragPoint = point,
        onEnd: _dragEnd,
        onMenu: () => _showPaneMenu(pane),
        child: child,
      ),
    );
  }

  void _dropAction(HubDropAction action, HubDragData? data) {
    if (_manipulating) return;
    final panes = data?.panes ?? _chosenPanes;
    if (panes.isEmpty) return;
    _dragEnd();
    switch (action) {
      case HubDropAction.select:
        _select(panes);
      case HubDropAction.hide:
        unawaited(_hidePanes(panes));
      case HubDropAction.trash:
        unawaited(_trashPanes(panes));
      case HubDropAction.more:
        if (panes.length == 1) {
          unawaited(_showPaneMenu(panes.first));
        } else {
          _notice('더보기는 칸 하나를 골라 주세요.');
        }
    }
  }

  Future<void> _hidePanes(List<Pane> panes) async {
    final newlyHidden = panes
        .where((pane) => !hubModel.view.hidden.contains(pane.viewKey))
        .toList();
    await hubModel.hide(panes, true);
    if (!mounted) return;
    setState(_chosen.clear);
    _actionNotice(
      SnackBar(
        content: Text('${newlyHidden.length}개를 이 폰에서 숨겼어요. 작업은 계속 실행돼요.'),
        action: SnackBarAction(
          label: '되돌리기',
          onPressed: () => hubModel.hide(newlyHidden, false),
        ),
      ),
    );
  }

  Future<void> _movePanes(
    HubDragData data,
    Pane target,
    String direction,
  ) async {
    if (_manipulating) return;
    _dragEnd();
    setState(() => _manipulating = true);
    try {
      await HubActions(widget.server).move(data.panes, target, direction);
      if (mounted) setState(_chosen.clear);
    } catch (error) {
      _notice(desktopError(error));
    } finally {
      await hubModel.refresh();
      if (mounted) setState(() => _manipulating = false);
    }
  }

  /// 칸 하나 또는 방 하나를 통째로 고른 것이면 그 기기·방 — 칸 메뉴와 같은 닫기 길로 보낼 수 있다.
  (HubSection, HubRoom)? _closeHome(List<Pane> panes) {
    final keys = {for (final p in panes) p.viewKey};
    for (final section in hubModel.sections) {
      for (final room in section.rooms) {
        final open = {for (final p in room.panes) if (!p.closed) p.viewKey};
        if (!open.containsAll(keys)) continue;
        if (keys.length == 1 || keys.length == open.length) return (section, room);
      }
    }
    return null;
  }

  Future<void> _trashPanes(List<Pane> panes) async {
    if (_manipulating) return;
    // 칸·방 하나는 칸 메뉴와 같은 닫기 확인(멈추는 것을 줄로 보이고 되돌리기를 준다)으로 — 여러 방에 걸친 것만 아래 길이다.
    final home = _closeHome(panes);
    if (home != null) {
      final (section, room) = home;
      final closed = await closePaneFlow(
        context,
        server: widget.server,
        pane: panes.length == 1 ? panes.first : null,
        room: room,
        rooms: section.rooms,
        onOpen: _open,
        onChanged: hubModel.refresh,
      );
      if (closed && mounted) setState(_chosen.clear);
      return;
    }
    setState(() => _manipulating = true);
    try {
      final actions = HubActions(widget.server);
      final targets = await actions.prepare(panes);
      if (!mounted) return;
      final names = panes.map((p) => p.rowTitle).take(4).join('\n');
      Future<bool> confirm() => desktopConfirm(
        context,
        '${panes.length}개 칸을 닫을까요? 진행 중인 작업도 영향을 받아요.\n\n$names',
        action: '닫기',
      );
      final shells = panes.every((p) => p.isShell);
      if (!shells && !await confirm()) return;
      var result = await actions.close(targets, idleOnly: shells);
      if (result.needsConfirmation) {
        if (!mounted || !await confirm()) return;
        result = await actions.close(targets, idleOnly: false);
      }
      if (!mounted) return;
      setState(_chosen.clear);
      _actionNotice(
        SnackBar(
          content: Text('${panes.length}개 칸을 닫았어요.'),
          duration: const Duration(seconds: 8),
          action: result.restores.isEmpty
              ? null
              : SnackBarAction(
                  label: '되살리기',
                  onPressed: () async {
                    try {
                      await actions.restore(result.restores);
                    } catch (error) {
                      _notice(desktopError(error));
                    }
                    await hubModel.refresh();
                  },
                ),
        ),
      );
    } catch (error) {
      if (error is HubCloseException && error.restores.isNotEmpty && mounted) {
        _actionNotice(
          SnackBar(
            content: Text(error.message),
            duration: const Duration(seconds: 8),
            action: SnackBarAction(
              label: '닫힌 칸 되살리기',
              onPressed: () async {
                try {
                  await HubActions(widget.server).restore(error.restores);
                } catch (failure) {
                  _notice(desktopError(failure));
                }
                await hubModel.refresh();
              },
            ),
          ),
        );
      } else {
        _notice(desktopError(error));
      }
    } finally {
      await hubModel.refresh();
      if (mounted) setState(() => _manipulating = false);
    }
  }

  void _showHidden() {
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      builder: (context) => SafeArea(
        child: SizedBox(
          height: MediaQuery.sizeOf(context).height * .65,
          child: ListenableBuilder(
            listenable: hubModel,
            builder: (context, _) {
              final hidden = _allHubPanes
                  .where((p) => hubModel.view.hidden.contains(p.viewKey))
                  .toList();
              return ListView(
                children: [
                  ListTile(
                    title: Text('숨긴 칸 ${hidden.length}개'),
                    subtitle: const Text('이 폰에서만 숨겨져 있어요. 작업은 계속 실행돼요.'),
                  ),
                  TextButton.icon(
                    icon: const Icon(Icons.visibility_outlined),
                    label: const Text('전부 다시 보이기'),
                    onPressed: () =>
                        hubModel.setView(hubModel.view.copyWith(hidden: {})),
                  ),
                  for (final pane in hidden)
                    ListTile(
                      key: ValueKey('hub-restore-${pane.viewKey}'),
                      title: Text(pane.rowTitle),
                      subtitle: Text(pane.displayName),
                      trailing: const Icon(Icons.visibility_outlined),
                      onTap: () => hubModel.hide([pane], false),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }

  void _showSubagents(Pane pane) {
    showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (context) => SafeArea(
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxHeight: MediaQuery.sizeOf(context).height * .65,
          ),
          child: ListenableBuilder(
            listenable: hubModel,
            builder: (context, _) {
              final current = _allHubPanes
                  .where((p) => p.viewKey == pane.viewKey)
                  .firstOrNull;
              final tasks = current?.hasRunningSubagents == true
                  ? current!.subagents
                  : <String>[];
              return ListView(
                shrinkWrap: true,
                children: [
                  ListTile(
                    title: Text('실행 중인 서브에이전트 ${tasks.length}개'),
                    subtitle: Text(current?.rowTitle ?? pane.rowTitle),
                  ),
                  if (tasks.isEmpty)
                    const ListTile(title: Text('실행 중인 하위 작업이 없어요.')),
                  for (final task in tasks)
                    ListTile(
                      leading: Icon(
                        Icons.account_tree_outlined,
                        color: StatusStyle.successText(
                          Theme.of(context).colorScheme,
                        ),
                      ),
                      title: Text(task),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
  }
}
