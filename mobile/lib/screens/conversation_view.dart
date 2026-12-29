import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_markdown_plus/flutter_markdown_plus.dart';

import '../background_grace.dart';
import '../chat_markdown.dart';
import '../chat_pictures.dart';
import '../inline_result.dart';
import '../conversation.dart';
import '../conversation_cache.dart';
import '../my_prompts.dart' show ConversationJump;
import '../file_link.dart';
import '../grid.dart' show DefaultColor, flagInverse;
import '../server.dart';
import '../server_image.dart';
import '../status_style.dart';
import '../student_art.dart';
import '../student_walk.dart';
import '../term_session.dart';
import '../contrast.dart';
import '../look.dart';
import '../twins_loading.dart';
import 'controls.dart';
import 'conversation_asks.dart';
import 'engine_sheet.dart';
import '../apple_look.dart';
import '../glass.dart';
import '../glyphs.dart';

/// 학생 화면의 두 얼굴 — 격자 그대로(터미널)와 다시 그린 쪽(대화, 셸 칸은 명령 묶음). 웹이 「웹 터미널」과
/// 「대화 보기」를 주소 둘로 가른 것(2026-08-25)을 한 화면 안의 전환으로 옮겼다.
enum PaneView { terminal, chat }

/// 대화 보기의 입력줄. 바로 치기가 없다 — 화면의 입력상자를 안 보고 치니 한 번에 보낸다.
class ChatComposer extends StatelessWidget {
  const ChatComposer({
    super.key,
    required this.controller,
    required this.focusNode,
    required this.enabled,
    required this.onSend,
    this.leading,
    this.onStop,
    this.photos = const [],
    this.onRemovePhoto,
    this.files = const [],
    this.onRemoveFile,
    this.hint = '메시지 보내기',
    this.stopTip = '멈추기 (esc)',
    this.command = false,
    this.busy = false,
    this.autofocus = false,
    this.header,
  });

  /// 글칸 위의 한 줄(폴더·모델) — 판 안에 같이 선다.
  final Widget? header;

  /// 보내는 중 — 단추가 돌고 두 번 안 보낸다.
  final bool busy;
  final bool autofocus;

  final String hint;
  final String stopTip;

  /// 셸 명령 칸 — 자동 대문자·고침·똑똑한 따옴표가 명령을 바꾸지 않게 터미널 입력칸처럼 끈다.
  final bool command;

  final TextEditingController controller;
  final FocusNode focusNode;
  final bool enabled;
  final VoidCallback onSend;
  final Widget? leading;

  /// 입력상자에 붙여 두고 아직 안 보낸 사진 — 대화 보기는 상자의 `[Image #1]` 이 안 보인다.
  final List<Uint8List> photos;

  /// 붙인 사진 하나 빼기(몇째인지). 없으면 미리보기에 X 가 없다.
  final ValueChanged<int>? onRemovePhoto;

  /// 상자에 경로로 넣어 둔 파일 이름.
  final List<String> files;
  final ValueChanged<int>? onRemoveFile;

  /// 작업 중일 때만 — esc 로 멈춘다.
  final VoidCallback? onStop;

  @override
  Widget build(BuildContext context) => isApple(context) ? _card() : Padding(
    // 앞 단추(사진)는 제 누름 영역에 숨을 갖고 있다 — 없으면 화면 여백만큼 띄운다.
    padding: EdgeInsets.fromLTRB(leading == null ? Look.pagePad : 4, 8, Look.pagePad, 8),
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (photos.isNotEmpty || files.isNotEmpty)
          _PendingPhotos(
            photos,
            files: files,
            onRemove: enabled ? onRemovePhoto : null,
            onRemoveFile: enabled ? onRemoveFile : null,
          ),
        ?header,
        _row(),
      ],
    ),
  );

  /// iOS — Rex 처럼 떠 있는 카드에 글칸이 위, 사진·멈추기·보내기 줄이 아래.
  Widget _card() => ComposerCard(
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (photos.isNotEmpty || files.isNotEmpty)
          _PendingPhotos(
            photos,
            files: files,
            onRemove: enabled ? onRemovePhoto : null,
            onRemoveFile: enabled ? onRemoveFile : null,
          ),
        ?header,
        _field(composerField(hint)),
        Row(
          children: [
            ?leading,
            const Spacer(),
            if (onStop != null)
              IconButton(onPressed: onStop, icon: Icon(Glyphs.stop_circle_outlined), tooltip: stopTip),
            _send(Look.appleSend),
          ],
        ),
      ],
    ),
  );

  Widget _field(InputDecoration decoration) => TextField(
    controller: controller,
    focusNode: focusNode,
    enabled: enabled,
    autofocus: autofocus,
    minLines: 1,
    maxLines: Look.inputMaxLines,
    textInputAction: TextInputAction.newline,
    autocorrect: !command,
    enableSuggestions: !command,
    smartDashesType: command ? SmartDashesType.disabled : null,
    smartQuotesType: command ? SmartQuotesType.disabled : null,
    // 16px 아래로 내리면 iOS 가 포커스 때 화면을 확대한다.
    style: const TextStyle(fontSize: 16),
    decoration: decoration,
  );

  Widget _send(double size) => ListenableBuilder(
    listenable: controller,
    builder: (context, _) => SendButton(
      ready: controller.text.trim().isNotEmpty || photos.isNotEmpty || files.isNotEmpty,
      busy: busy,
      onPressed: enabled ? onSend : null,
      round: true,
      size: size,
    ),
  );

  Widget _row() => Row(
    crossAxisAlignment: CrossAxisAlignment.end,
    children: [
      ?leading,
      Expanded(child: _field(InputDecoration(hintText: hint))),
      if (onStop != null) ...[
        const SizedBox(width: 4),
        IconButton(
          onPressed: onStop,
          icon: Icon(Glyphs.stop_circle_outlined),
          tooltip: stopTip,
        ),
      ],
      const SizedBox(width: 8),
      _send(Look.tap),
    ],
  );
}

class _PendingPhotos extends StatelessWidget {
  const _PendingPhotos(this.photos, {this.files = const [], this.onRemove, this.onRemoveFile});
  final List<Uint8List> photos;
  final List<String> files;
  final ValueChanged<int>? onRemove;
  final ValueChanged<int>? onRemoveFile;

  String get _label => [
    if (photos.isNotEmpty) '보낼 사진 ${photos.length}장',
    if (files.isNotEmpty) '보낼 파일 ${files.length}개',
  ].join(', ');

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(Look.tap, 0, 0, Look.groupTitleGap),
    child: Semantics(
      label: _label,
      child: Row(
        children: [
          // 여러 장이면 옆으로 민다 — 안내 글은 늘 보인다.
          Flexible(
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                children: [
                  for (final (i, p) in photos.indexed) ...[
                    if (i > 0) const SizedBox(width: Look.groupTitleGap),
                    _thumb(p, i),
                  ],
                  for (final (i, name) in files.indexed) ...[
                    if (i > 0 || photos.isNotEmpty) const SizedBox(width: Look.groupTitleGap),
                    _file(context, name, i),
                  ],
                ],
              ),
            ),
          ),
          const SizedBox(width: Look.groupTitleGap),
          Text(
            '보내면 함께 가요',
            style: TextStyle(
              fontSize: Look.sub,
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    ),
  );

  /// 파일은 그림이 없으니 이름 칸 — 높이는 사진 칸과 같은 48, 칸 전체가 빼기 누름 영역.
  Widget _file(BuildContext context, String name, int i) {
    final scheme = Theme.of(context).colorScheme;
    final chip = Container(
      height: Look.attachThumb,
      constraints: const BoxConstraints(maxWidth: 168),
      padding: const EdgeInsets.fromLTRB(10, 0, 8, 0),
      decoration: TwinTone.of(context).plate(Look.smallCorners),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(Glyphs.insert_drive_file_outlined, size: 18, color: scheme.onSurfaceVariant),
          const SizedBox(width: 6),
          Flexible(
            child: Text(
              name,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: Look.sub, color: scheme.onSurface),
            ),
          ),
          if (onRemoveFile != null) ...[
            const SizedBox(width: 6),
            Icon(Glyphs.close, size: 16, color: scheme.onSurfaceVariant),
          ],
        ],
      ),
    );
    final remove = onRemoveFile;
    if (remove == null) return chip;
    return Tooltip(
      message: '파일 빼기',
      child: Semantics(
        button: true,
        label: '$name 빼기',
        excludeSemantics: true,
        child: GestureDetector(behavior: HitTestBehavior.opaque, onTap: () => remove(i), child: chip),
      ),
    );
  }

  // 48 칸 전체가 누름 영역(44 이상)이고 X 는 표시다 — 칸 밖으로 X 를 내밀면 옆으로 미는 줄이 잘라 못 누른다.
  Widget _thumb(Uint8List p, int i) {
    final image = ClipRRect(
      borderRadius: Look.smallCorners,
      child: Image.memory(p, width: Look.attachThumb, height: Look.attachThumb, fit: BoxFit.cover),
    );
    final remove = onRemove;
    if (remove == null) return image;
    return Tooltip(
      message: '사진 빼기',
      child: Semantics(
        button: true,
        label: '사진 ${i + 1} 빼기',
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: () => remove(i),
          child: Stack(
            children: [
              image,
              Positioned(
                top: 3,
                right: 3,
                child: Container(
                  width: 20,
                  height: 20,
                  decoration: const BoxDecoration(color: Color(0x99000000), shape: BoxShape.circle),
                  child: Icon(Glyphs.close, size: 14, color: Colors.white),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// 한 pane 의 대화를 말풍선으로. 격자 소켓(`session`)은 그대로 살려 두고 화면 글에서
/// 선택 메뉴를 읽어 단추로 세운다 — 승인·질문을 대화에서 바로 답한다.
class ConversationView extends StatefulWidget {
  const ConversationView({
    super.key,
    required this.server,
    required this.pane,
    required this.session,
    required this.accent,
    this.senderAccents = const {},
    required this.onTerminal,
    this.bottomTick = 0,
    this.active = true,
    this.draft,
    this.conversation,
    this.readOnly = false,
    this.asksOnly = false,
    this.jump,
    this.top = 0,
    this.bottom,
  });

  final Server server;

  /// 대화 위에 떠 있는 앱바와 입력줄의 높이 — [bottom] 이 있으면 대화가 그 둘 뒤로 흐르고, 폴더·모델 줄은 입력줄이 싣는다.
  final double top;
  final double? bottom;

  /// 대화 없이 묻는 카드(승인·선택지)만 세운다 — 쪽지 시트가 대화 화면으로 가지 않고 그 자리에서 답하게 한다.
  /// 고르기 판정·키 보내기·mod 결정을 두 곳에 두지 않으려고 같은 보기를 쓴다.
  final bool asksOnly;

  /// 화면이 쥔 기록 — 보낸 말을 기록보다 먼저 세운다([Conversation.echo]). 없으면 제 것을 쓴다.
  final Conversation? conversation;
  final bool readOnly;

  /// Info 시트의 「내 프롬프트」가 이 보기를 그 말 자리로 옮기는 손잡이.
  final ConversationJump? jump;

  final Pane pane;
  final TermSession session;
  final Color accent;

  /// 학생 이름 → 데스크톱 학생색. 다른 학생이 넣은 말(tell·보고)의 말풍선을 그 학생 색으로 칠한다.
  final Map<String, int> senderAccents;
  final VoidCallback onTerminal;

  /// 보낼 때마다 오른다 — 맨 아래로 내리고 곧바로 한 번 더 받는다.
  final int bottomTick;

  /// 보이는 쪽인가. 터미널 쪽으로 밀어 둔 동안은 살려만 두고 대화를 받지 않는다.
  final bool active;

  /// 대화 입력칸 — 승인 카드의 거절이 여기 쓴 글을 까닭으로 함께 보낸다.
  final TextEditingController? draft;

  @override
  State<ConversationView> createState() => _ConversationViewState();
}

class _ConversationViewState extends State<ConversationView> {
  static const _pollEvery = Duration(milliseconds: 1500);

  /// 서버가 다음 대화 행을 기다려 주는 한도. 그동안 타이머 바퀴는 `_polling` 에 걸려 쉰다.
  static const _waitMs = 15000;

  late final _conv = widget.conversation ?? Conversation();
  final _scroll = ScrollController();

  /// 입력줄 위에 뜬 카드(승인·선택지)의 높이.
  double _cardsH = 0;

  /// 대화가 이만큼 위에서 끝나야 마지막 말이 떠 있는 것에 가리지 않는다.
  double get _foot => widget.bottom == null ? 0 : widget.bottom! + _cardsH;

  /// 기록 칸(말풍선·답한 질문 등)마다의 열쇠 — 「내 프롬프트」가 그 칸을 찾아 맨 위에 세운다. 도구 묶음은
  /// 받을 때마다 새로 묶여 열쇠가 바뀌니 달지 않는다.
  final _rowKeys = Expando<GlobalKey>();
  final _open = Set<Object>.identity();
  List<Object> _rows = const [];
  int _rowsVersion = -1;
  Timer? _timer;
  bool _polling = false;

  /// 받기 한 판의 번호 — 오르면 날아가던 받기의 답은 버린다.
  int _pollRound = 0;
  bool _loaded = false;
  bool _cached = false;
  bool _receivedLive = false;
  bool _bootstrapping = true;
  bool _missing = false;
  String? _error;
  bool _awayFromBottom = false;

  /// 위로 올려 보는 동안 맨 위에 붙인 내 말 — 화면 맨 위 줄 위로 가장 가까운 것이고, 그 말의 위 끝이 화면 위로 밀렸을 때만.
  ChatBubble? _pinned;

  /// 이동해 도착한 칸 — [tick] 이 오를 때마다 그 칸이 한 번 반짝인다.
  ({Object? row, int tick}) _flash = (row: null, tick: 0);

  /// 원본의 첫 답은 기록 꼬리 512KB(`socket.rs TRANSCRIPT_TAIL`)라 그보다 긴 대화는 앞이 빠진다 — 맨 위에 닿으면
  /// 저장본 창구에서 한 쪽씩 거슬러 받아 앞에 붙인다. 저장본 꼴은 시각을 남겨 말풍선 시계가 그대로다(`history=1` 은 걷는다).
  static const _tailBytes = 512 * 1024;

  /// 앞에 붙인 쪽의 첫 바이트. null 이면 아직 원본 꼬리뿐이라 끝 쪽부터 받아 갈아 끼운다.
  int? _olderStart;
  bool _olderAvailable = false;
  bool _olderLoading = false;
  String? _olderError;

  /// 대화를 통째로 갈아 끼울 때마다 오른다 — 그 전에 떠난 조각이 늦게 오면 옛 자리의 줄이라 버린다.
  int _epoch = 0;
  bool _menuHeld = false;

  /// 고를 때 화면에 있던 창. 접어 두는 동안 다른 창이 서면 기다리지 않고 바로 보인다.
  PromptMenu? _heldFrom;

  /// 접기가 끝나는 때 다시 그린다 — 답을 기다리는 TUI 는 화면이 멈춰 있어 다른 계기가 오지 않는다.
  Timer? _holdTimer;

  /// 창이 남는 누름(상자 켜기·탭 옮기기·굴리기) 직후의 메뉴 — 화면이 바뀌기 전 두 번째 누름은 옛 커서로 셈하게 되니 막는다.
  PromptMenu? _busyMenu;
  DateTime _busyUntil = DateTime.fromMillisecondsSinceEpoch(0);

  /// 그 칸 mod 의 지금. 옛 데스크톱·mod 없는 칸이면 비어 있다.
  ModLive _live = const ModLive();
  bool _liveRunning = false;
  bool _liveGone = false;
  Timer? _liveRetry;
  Completer<void>? _liveWake;

  /// 결정을 못 보낸 요청 — 그 요청은 화면 키로 고른다.
  final _refused = <String>{};

  /// 접힌 대기열의 질문 카드에서 고른 답. ⇧← 로 편 창이 그 질문을 보이면 그 칸을 고르고, 다른 질문이면 ⇧← 로 넘겨 가며
  /// 찾는다([left] 번까지). 키를 미리 다 보내지 않는 까닭 — 건너뛴 질문이 있으면 창의 첫 질문이 카드의 것과 달라
  /// 엉뚱한 질문에 답이 간다. 창이 안 열리거나 못 찾으면 버리고 화면의 창 카드가 선다.
  ({CodexAsk ask, int option, String text, int left, String seen})? _codexAim;
  Timer? _codexAimTimer;

  /// 대기열이 걷힌 질문에 카드에서 고른 답(열쇠 [CodexAsk.key]) — 다 고르면 한 말로 보낸다.
  final _codexChat = <String, String>{};
  String? _codexChatError;

  /// 「나중에」로 접은 질문 — 앱이 도는 동안 다시 안 세운다.
  final _codexHidden = <String>{};

  /// 대기열 창에서 고른 질문 — 창은 바로 닫혀도 답 봉투가 기록에 닿기까지 미답으로 남아, 그사이 같은 질문을 말로 또 묻지 않는다.
  final _codexAnswered = <String>{};

  @override
  void initState() {
    super.initState();
    BackgroundGrace.instance.addListener(_graceChanged);
    _scroll.addListener(_onScroll);
    widget.jump?.attach(toTop: _rowToTop, topOf: _topOf);
    _loaded = widget.readOnly || _conv.items.isNotEmpty;
    unawaited(_bootstrap());
  }

  Future<void> _bootstrap() async {
    if (!widget.readOnly && !widget.asksOnly && _conv.items.isEmpty) {
      try { await _hydrate().timeout(const Duration(milliseconds: 150)); }
      on TimeoutException { /* A slow disk must not delay the source request. */ }
    }
    _bootstrapping = false;
    if (mounted && widget.active && BackgroundGrace.instance.live) _start();
  }

  Future<void> _hydrate() async {
    final cache = ConversationCache.of(widget.server);
    cache.warm([widget.pane], priority: true);
    try {
      final saved = await cache.repository.openPane(widget.pane);
      if (!mounted || widget.server.isClosed || _receivedLive || _conv.items.isNotEmpty || saved == null) return;
      _conv.hydrateArchive(saved.raw, next: saved.entry.cursor, source: saved.entry.source);
      setState(() { _loaded = true; _cached = true; });
    } catch (_) {
      // A bad cache is ignored; the source still gets a fresh request.
    }
  }

  @override
  void didUpdateWidget(ConversationView old) {
    super.didUpdateWidget(old);
    if (old.active != widget.active) _graceChanged();
    if (old.bottomTick != widget.bottomTick) {
      _toBottom();
      Timer(const Duration(milliseconds: 400), _poll);
    }
    if (old.jump != widget.jump) {
      old.jump?.detach();
      widget.jump?.attach(toTop: _rowToTop, topOf: _topOf);
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    _holdTimer?.cancel();
    _codexAimTimer?.cancel();
    _liveRetry?.cancel();
    if (_liveWake?.isCompleted == false) _liveWake!.complete();
    BackgroundGrace.instance.removeListener(_graceChanged);
    widget.jump?.detach();
    _scroll.dispose();
    super.dispose();
  }

  void _graceChanged() {
    if (BackgroundGrace.instance.live && widget.active) {
      // 뒤에 다녀오는 사이 날아가던 받기는 끊긴 연결에 매달렸을 수 있다 — 끝나길 기다리지 않고 버린 뒤 새로 받는다.
      _pollRound++;
      _polling = false;
      _start();
    } else {
      _timer?.cancel();
      _timer = null;
    }
  }

  void _start() {
    if (widget.readOnly || _bootstrapping) return;
    if (!widget.asksOnly) {
      _poll();
      _timer ??= Timer.periodic(_pollEvery, (_) => _poll());
    }
    unawaited(_liveLoop());
  }

  bool get _liveWanted =>
      mounted && !widget.readOnly && widget.active && BackgroundGrace.instance.live && !_liveGone;

  /// 원본의 `/term/mod-live` 에 매달린다 — 바뀔 때만 답이 온다.
  Future<void> _liveLoop() async {
    if (_liveRunning) return;
    _liveRunning = true;
    int? seq;
    try {
      while (_liveWanted) {
        try {
          final next = await widget.server.modLive(
            widget.pane.id,
            machine: widget.pane.machine,
            seq: seq,
          );
          if (!mounted) return;
          if (next == null) {
            _liveGone = true;
            return;
          }
          seq = next.seq;
          setState(() => _live = next);
        } on ServerException catch (e) {
          // 닿았는데 거절한 것(이전 버전·없는 칸)은 다시 묻지 않는다. 끊김만 잠깐 뒤 다시.
          final status = e.status ?? 0;
          if (status >= 400 && status < 500) {
            _liveGone = true;
            return;
          }
          seq = null;
          final wake = Completer<void>();
          _liveRetry = Timer(const Duration(seconds: 2), wake.complete);
          _liveWake = wake;
          await wake.future;
        }
      }
    } finally {
      _liveRunning = false;
    }
  }

  ModLive get _liveNow {
    if (_refused.isEmpty) return _live;
    return ModLive(
      live: _live.live,
      seq: _live.seq,
      session: _live.session,
      turnOpen: _live.turnOpen,
      compacting: _live.compacting,
      question: _live.question,
      tools: _live.tools,
      permissions: [for (final p in _live.permissions) if (!_refused.contains(p.id)) p],
    );
  }

  /// 승인 요청에 mod 결정으로 답한다(원격 승인 계약과 같은 요청 id). 거절이면 입력칸 글이 까닭이다.
  Future<void> _decide(ModPermission p, bool allow) async {
    final draft = widget.draft;
    final message = allow ? '' : (draft?.text.trim() ?? '');
    if (!allow) draft?.clear();
    HapticFeedback.selectionClick();
    setState(_holdMenu);
    _toBottom();
    try {
      await widget.server.modDecide(
        widget.pane.id,
        session: _live.session,
        id: p.id,
        allow: allow,
        message: message,
        machine: widget.pane.machine,
      );
    } on ServerException {
      if (mounted) setState(() => _refused.add(p.id));
    }
  }

  /// 대화 안 카드가 사람 대신 칸에 넣는 말(로그인 돌아온 주소) — 입력칸으로 보낸 말과 같은 길로 간다.
  Future<void> _sendText(String text) async {
    final echo = _conv.echo(text);
    setState(() {});
    _toBottom();
    try {
      await widget.session.reply(text, chat: true);
    } on ServerException {
      _conv.withdraw(echo);
      if (mounted) setState(() {});
      rethrow;
    }
  }

  Future<void> _poll() async {
    if (_polling || !mounted || widget.readOnly || widget.asksOnly) return;
    _polling = true;
    final round = _pollRound;
    var again = false;
    try {
      final pane = widget.pane;
      final from = _conv.offset;
      final epoch = _epoch;
      final waited = _loaded && !_missing && !_cached && _receivedLive;
      final chunk = await widget.server.transcriptRaw(
        pane.id,
        from,
        machine: pane.machine,
        waitMs: waited ? _waitMs : null,
        source: _conv.source,
      );
      if (!mounted || round != _pollRound) return;
      if (epoch != _epoch) {
        again = true;
        return;
      }
      if (chunk == null) {
        if (_cached) return;
        setState(() {
          _missing = true;
          _loaded = true;
          _error = null;
        });
        return;
      }
      _receivedLive = true;
      final wasCached = _cached;
      _cached = false;
      // 기다려 받은 새 줄이면 곧바로 다음 줄을 기다린다 — 타이머 박자를 안 기다린다.
      again = waited && !chunk.reset && chunk.offset > from && widget.active;
      if (!_conv.apply(chunk.raw, reset: chunk.reset, next: chunk.offset, source: chunk.source)) {
        // 세션이 바뀌었다 — 다음 바퀴가 꼬리부터 다시 받는다.
        _conv.clear();
        _open.clear();
        _olderAvailable = false;
        _olderStart = null;
      } else if (chunk.reset) {
        _olderAvailable = chunk.offset > _tailBytes;
        _olderStart = null;
        _olderError = null;
        // 그림이 많은 기록은 끝 창에 말이 몇 줄뿐이다 — 화면이 덜 차면 손가락을 안 움직여도 앞 쪽을 잇는다.
        if (_olderAvailable) WidgetsBinding.instance.addPostFrameCallback((_) { if (mounted) _onScroll(byItself: true); });
      }
      if (_loaded && !_missing && !wasCached && _rowsVersion == _conv.version) return;
      setState(() {
        _loaded = true;
        _missing = false;
        _error = null;
      });
    } on ServerException catch (e) {
      // 한 번 못 받은 것 — 이미 그린 대화는 그대로 두고, 처음이면 이유를 보인다.
      if (mounted && !_loaded && round == _pollRound) setState(() => _error = e.message);
    } finally {
      // 버린 받기는 뒤를 잇지 않는다 — 새 받기가 이미 돌고 있다.
      if (round == _pollRound) {
        _polling = false;
        if (again && mounted) unawaited(_poll());
      }
    }
  }

  void _onScroll({bool byItself = false}) {
    final away = _scroll.hasClients && _scroll.offset > 240;
    if (away != _awayFromBottom) setState(() => _awayFromBottom = away);
    _queuePin();
    // 거꾸로 선 목록이라 맨 위까지 남은 거리가 extentAfter 다. 맨 위에 닿기 몇 화면 전에 미리 받아 두어 올리는
    // 손가락이 「불러오는 중」에 걸리지 않게 한다.
    if (_olderAvailable && !_olderLoading && _olderError == null && _scroll.hasClients &&
        _scroll.position.extentAfter < _olderAhead * _scroll.position.viewportDimension) {
      unawaited(_loadOlder(byItself: byItself));
    }
  }

  static const _olderAhead = 3;

  late final _pictures = ChatPictures(
    (p) => widget.server.transcriptPicture(widget.pane, source: _conv.source, at: p.at, n: p.n),
  );

  /// 바로 앞 한 쪽을 받아 붙인다. 처음엔 끝 쪽으로 원본 꼬리를 갈아 끼운다 — 꼬리는 걸러지지 않은 원문이라 어디서
  /// 시작하는지 모른다. 받는 사이 새로 붙은 줄은 갈아 끼운 자리부터 다음 바퀴가 잇는다. 칸이 다른 기록으로 옮겨 갔으면
  /// 그만둔다 — 지금 대화는 새 기록의 꼬리가 다시 채운다. 쪽을 모르는 옛 원본이면 처음부터 다 받는다 — 몇 분이 걸릴 수
  /// 있어 사람이 청하지 않은 받기([byItself])는 거기서 멈추고, 못 받아도 말없이 단추만 남긴다.
  Future<void> _loadOlder({bool byItself = false}) async {
    if (_olderLoading || !mounted) return;
    setState(() {
      _olderLoading = true;
      _olderError = null;
    });
    final before = _olderStart;
    final source = _conv.source;
    try {
      final page = await widget.server.conversationArchivePage(widget.pane, before: before, source: source);
      if (!mounted) return;
      if (page == null) {
        if (byItself) {
          setState(() => _olderLoading = false);
        } else {
          await _loadAllOlder();
        }
        return;
      }
      final moved = (before != null && page.reset) ||
          (page.source.isNotEmpty && source.isNotEmpty && page.source != source);
      var kept = !moved;
      if (kept && before == null) {
        _epoch++;
        _conv.hydrateArchive(page.raw, next: page.offset, source: page.source.isEmpty ? source : page.source);
      } else if (kept) {
        kept = await _conv.prependArchive(page.raw);
        if (!mounted) return;
      }
      // 붙이는 사이 대화가 갈렸으면 앞 쪽 자리는 새 대화를 받은 쪽(_poll)이 다시 정했다.
      if (kept) _olderStart = page.start;
      setState(() {
        _olderLoading = false;
        if (kept || moved) _olderAvailable = kept && page.start > 0;
      });
      // 붙인 쪽이 짧아 아직 맨 위 가까이면 손가락을 더 안 움직여도 다음 쪽을 잇는다.
      if (kept) WidgetsBinding.instance.addPostFrameCallback((_) { if (mounted) _onScroll(); });
    } catch (e) {
      if (mounted) {
        setState(() {
          _olderLoading = false;
          if (!byItself) _olderError = e is ServerException ? e.message : '연결이 끊겨 앞 대화를 받지 못했어요';
        });
      }
    }
  }

  /// 쪽을 모르는 옛 원본 — 처음부터 지금 자리까지 저장본 조각으로 받아 대화를 갈아 끼운다.
  Future<void> _loadAllOlder() async {
    final target = _conv.offset;
    final source = _conv.source;
    final raw = StringBuffer();
    var cursor = 0;
    var held = '';
    final deadline = DateTime.now().add(const Duration(minutes: 2));
    try {
      while (cursor < target) {
        if (DateTime.now().isAfter(deadline)) {
          throw const ServerException('앞 대화가 길어 시간 안에 다 못 받았어요');
        }
        final chunk = await widget.server.conversationArchive(widget.pane, cursor, held);
        if (!mounted) return;
        final next = chunk['offset'], text = chunk['raw'], origin = chunk['source'];
        if (next is! int || text is! String) throw const ServerException('앞 대화 조각을 읽지 못했어요');
        final moved = (cursor != 0 && chunk['reset'] == true) ||
            (origin is String && origin.isNotEmpty && source.isNotEmpty && origin != source);
        if (moved) {
          setState(() {
            _olderLoading = false;
            _olderAvailable = false;
          });
          return;
        }
        if (next <= cursor) break;
        raw.write(text);
        cursor = next;
        if (origin is String) held = origin;
      }
      _epoch++;
      _conv.hydrateArchive(raw.toString(), next: cursor, source: held.isEmpty ? source : held);
      setState(() {
        _olderLoading = false;
        _olderAvailable = false;
      });
    } catch (e) {
      if (mounted) {
        setState(() {
          _olderLoading = false;
          _olderError = e is ServerException ? e.message : '연결이 끊겨 앞 대화를 받지 못했어요';
        });
      }
    }
  }

  void _toBottom() {
    if (!_scroll.hasClients) return;
    _scroll.animateTo(
      0,
      duration: const Duration(milliseconds: 220),
      curve: Curves.easeOut,
    );
  }

  /// 붙어 있는(그려진) 칸의 차례 범위. 하나도 없으면 null.
  (int, int)? _mountedSpan(List<Object> list) {
    int? lo, hi;
    for (final (i, r) in list.indexed) {
      if (r is! ChatItem || _rowKeys[r]?.currentContext == null) continue;
      lo ??= i;
      hi = i;
    }
    return lo == null ? null : (lo, hi!);
  }

  /// 그 칸의 위 끝을 화면 맨 위에 붙여 세우고 한 번 반짝인다. 목록은 게으르게 그려 먼 칸은 아직 없다 — 그려진
  /// 칸들의 평균 높이로 남은 거리를 어림해 그쪽으로 굴려 가고, 가는 길에 그 칸이 서면 멈춰 맞춘다.
  /// 뛰어 옮기면 어디로 갔는지 몰랐다(2026-12-14 「누르면 올라가는 느낌이 없고」).
  Future<bool> _rowToTop(Object row) async {
    final list = rows;
    final target = list.indexWhere((r) => identical(r, row));
    if (target < 0 || row is! ChatItem || !_scroll.hasClients) return false;
    final key = _rowKeys[row] ??= GlobalKey();
    bool arrived() => key.currentContext?.mounted ?? false;
    for (var tries = 0; tries < 12 && mounted && _scroll.hasClients; tries++) {
      final ctx = key.currentContext;
      if (ctx != null && ctx.mounted) {
        // 거꾸로 선 목록(맨 아래가 0)이라 칸의 위 끝은 끝쪽 가장자리다 — 1.0 이 목록 맨 위, 거기서 앱바 높이만큼 덜 간다.
        final box = ctx.findRenderObject();
        final reveal = box == null ? null : RenderAbstractViewport.maybeOf(box)?.getOffsetToReveal(box, 1.0).offset;
        if (reveal == null) return false;
        final pos = _scroll.position;
        await _scroll.animateTo(
          (reveal + widget.top).clamp(pos.minScrollExtent, pos.maxScrollExtent),
          duration: _rollSettle,
          curve: Curves.easeOutCubic,
        );
        if (mounted) setState(() => _flash = (row: row, tick: _flash.tick + 1));
        return true;
      }
      final span = _mountedSpan(list);
      if (span == null) return false;
      final way = target < span.$1 ? 1 : -1;
      final pos = _scroll.position;
      final next = (pos.pixels + way * _guessDistance(list, span, target)).clamp(pos.minScrollExtent, pos.maxScrollExtent);
      if (next == pos.pixels) return false;
      final pages = (next - pos.pixels).abs() / pos.viewportDimension;
      void stopOnArrival() {
        if (arrived() && _scroll.hasClients) _scroll.jumpTo(_scroll.offset);
      }

      _scroll.addListener(stopOnArrival);
      try {
        await _scroll.animateTo(
          next,
          duration: Duration(milliseconds: (220 + 90 * pages).clamp(220, 650).round()),
          curve: tries == 0 ? Curves.easeInCubic : Curves.linear,
        );
      } finally {
        _scroll.removeListener(stopOnArrival);
      }
      await WidgetsBinding.instance.endOfFrame;
    }
    return false;
  }

  static const _rollSettle = Duration(milliseconds: 320);

  /// 그려진 칸에서 [target] 까지 남은 거리 어림 — 그려진 칸의 평균 높이 × 사이 칸 수. 끝에 닿기 조금 앞에서
  /// 그 칸이 서도록 반 화면 덜 간다.
  double _guessDistance(List<Object> list, (int, int) span, int target) {
    var height = 0.0, count = 0;
    for (var i = span.$1; i <= span.$2; i++) {
      final r = list[i];
      final box = r is ChatItem ? _rowKeys[r]?.currentContext?.findRenderObject() : null;
      if (box is RenderBox && box.hasSize) {
        height += box.size.height;
        count++;
      }
    }
    final page = _scroll.position.viewportDimension;
    final each = count == 0 ? page / 4 : height / count;
    final between = target < span.$1 ? span.$1 - target : target - span.$2;
    return math.max(page / 2, between * each - page / 2);
  }

  /// 굴림 알림은 칸들이 새 자리에 그려지기 전에 와서 그때 재면 한 박자 옛 자리다 — 옮겨 간 말풍선이 아직 밀려 있는
  /// 것으로 보여 붙은 카드가 남았다. 그린 뒤 한 번 잰다.
  void _queuePin() {
    if (_pinQueued) return;
    _pinQueued = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _pinQueued = false;
      _updatePin();
    });
  }

  bool _pinQueued = false;

  /// 데스크톱 대화 보기와 같다 — 위로 올려 보는 동안만 붙이고, 맨 아래에선 「맨 아래로」처럼 걷는다.
  void _updatePin() {
    final pin = _awayFromBottom && !widget.asksOnly ? _topWhere(_isPrompt, cut: true) : null;
    if (!identical(pin, _pinned) && mounted) setState(() => _pinned = pin as ChatBubble?);
  }

  /// 사람이 직접 친 말만 — 쪽지·완료 보고(남이 넣은 말)와 codex 질문에 고른 답은 친 말이 아니다(Info 「내 프롬프트」와 같다).
  static bool _isPrompt(Object r) =>
      r is ChatBubble && r.mine && !r.sending && !r.queued;

  /// [wanted] 가운데 화면 맨 위 줄을 품은 칸 — 맨 위 줄의 칸에서 거슬러 올라가 처음 만나는 것.
  Object? _topOf(Set<Object> wanted) => _topWhere((r) => wanted.any((w) => identical(w, r)));

  /// [cut] 이면 맨 위 줄의 칸은 위 끝이 화면 위로 밀렸을 때만 든다 — 위 끝이 보이면 붙일 까닭이 없다.
  Object? _topWhere(bool Function(Object) wanted, {bool cut = false}) {
    if (!_scroll.hasClients || !mounted) return null;
    final view = context.findRenderObject();
    if (view is! RenderBox || !view.attached) return null;
    final top = view.localToGlobal(Offset.zero).dy + widget.top + 2;
    final list = rows;
    int? start;
    for (final (i, r) in list.indexed) {
      final box = r is ChatItem ? _rowKeys[r]?.currentContext?.findRenderObject() : null;
      if (box is! RenderBox || !box.attached) continue;
      final y = box.localToGlobal(Offset.zero).dy;
      if (y + box.size.height <= top) continue;
      // 맨 위를 덮은 칸이 열쇠 없는 도구 묶음이면 그 앞 칸부터.
      start = (cut ? y < top - 2 : y <= top) ? i : i - 1;
      // 찾는 칸의 위 끝이 맨 위에 보이면 붙일 것이 없다 — 이동해 세운 말 위에 그 앞 말이 덮였다.
      if (cut && start == i - 1 && wanted(r)) return null;
      break;
    }
    for (var i = start ?? -1; i >= 0; i--) {
      if (wanted(list[i])) return list[i];
    }
    return null;
  }

  List<Object> get rows {
    if (_rowsVersion != _conv.version) {
      _rows = [...groupRows(_conv.items), ..._conv.echoes];
      _rowsVersion = _conv.version;
    }
    return _rows;
  }

  /// 마지막 user 턴 뒤에 도구가 아직 없나 — 그러면 칸의 최신 도구 라벨은 앞 턴 것이다.
  static bool _promptAfterTools(List<Object> list) {
    for (var i = list.length - 1; i >= 0; i--) {
      final row = list[i];
      if (row is ToolRun) return false;
      if (row is ChatBubble && row.user) return true;
    }
    return false;
  }

  /// 화면에서 읽은 메뉴의 한 칸을 고른다 — 지금 커서 자리에서 그만큼 ↑↓ 옮기고(글 칸이면 [text] 를 치고) Enter.
  /// 번호 단축키는 AskUserQuestion 의 다중 선택에서 뜻이 달라 쓰지 않는다.
  void _pick(PromptMenu menu, int i, {String text = ''}) {
    final current = _menuToAct(menu);
    if (current == null || i < 0 || i >= current.options.length) return;
    // 승인 창의 「Yes」·「No」는 요청 id 로 답한다 — 화면 키는 그사이 다른 창이 뜨면 그것을 고른다.
    final decision = _liveNow.decisionFor(current, i);
    if (decision != null) {
      unawaited(_decide(decision.$2, decision.$1));
      return;
    }
    final step = menuStep(current, i, text: text);
    if (step == null || !widget.session.canSend) return;
    if (current.queued) _codexAnswered.addAll([for (final a in _conv.codexPending) if (codexAskShown(current, a)) a.key]);
    // 여러 개 고르기의 상자 켜고 끄기는 창이 그대로 남는다 — 카드를 접지 않고 화면이 바뀔 때까지만 막는다.
    _sendMenuKeys(current, step, stays: current.options[i].checked != null);
  }

  /// 질문 탭을 옮긴다 — Tab·Shift+Tab. 글 칸 자리에 커서가 있으면 Tab 이 안 먹어 한 칸 위로 먼저 뺀다.
  void _tab(PromptMenu menu, int j) {
    final current = _menuToAct(menu);
    if (current == null || !widget.session.canSend) return;
    final from = current.currentTab;
    if (from < 0 || j < 0 || j >= current.tabs.length || j == from) return;
    final s = widget.session;
    final cursor = current.cursor;
    if (cursor >= 0 && current.options[cursor].entry) s.arrow('A');
    for (var k = 0; k < (j - from).abs(); k++) {
      s.sendText(j > from ? '\t' : '\x1b[Z');
    }
    HapticFeedback.selectionClick();
    _markBusy(current);
  }

  /// 창이 낮아 굴러 숨은 선택지 쪽으로 커서를 옮긴다 — TUI 가 목록을 굴려 다음 화면에 보인다.
  void _reveal(PromptMenu menu, {required bool up}) {
    final current = _menuToAct(menu);
    if (current == null || !widget.session.canSend) return;
    final moves = menuReveal(current, up: up);
    if (moves == null) return;
    _sendMenuKeys(current, (moves: moves, text: '', enter: false), stays: true);
  }

  /// 누른 카드가 지금 화면의 메뉴와 같을 때만 그 메뉴를 준다. 직전 누름이 아직 화면에 안 닿았으면 null.
  PromptMenu? _menuToAct(PromptMenu menu) {
    final current = _menu;
    if (current == null || !_sameMenu(menu, current)) return null;
    final busy = _busyMenu;
    if (busy != null && DateTime.now().isBefore(_busyUntil) && _sameMenu(busy, current)) return null;
    return current;
  }

  void _sendMenuKeys(PromptMenu menu, MenuStep step, {required bool stays}) {
    final s = widget.session;
    for (var k = 0; k < step.moves.abs(); k++) {
      s.arrow(step.moves > 0 ? 'B' : 'A');
    }
    HapticFeedback.selectionClick();
    if (stays) {
      _markBusy(menu);
    } else {
      setState(_holdMenu);
      _toBottom();
    }
    unawaited(_typeAndEnter(step));
  }

  Future<void> _typeAndEnter(MenuStep step) async {
    final s = widget.session;
    // 화살표 바로 뒤의 Enter 는 질문 창이 커서를 옮기기 전에 읽혀 앞 칸을 고른 적이 있다(가상 아이폰 실측).
    var moved = step.moves != 0;
    try {
      if (step.text.isNotEmpty) {
        moved ? await s.sendTextAfter(step.text, TermSession.enterGap) : s.sendText(step.text);
        moved = true;
      }
      if (step.enter) moved ? await s.sendTextAfter('\r', TermSession.enterGap) : s.sendText('\r');
    } on ServerException {
      // 그사이 끊겼다 — 창이 그대로 남아 있으니 다시 누르면 된다.
    }
  }

  void _markBusy(PromptMenu menu) => setState(() {
        _busyMenu = menu;
        _busyUntil = DateTime.now().add(_menuHoldFor);
      });

  void _dismiss() {
    if (!widget.session.canSend || _menu == null) return;
    widget.session.sendText('\x1b');
    setState(_holdMenu);
  }

  /// 접힌 대기열 카드에서 고른 답 — 창을 열고(⇧←) 그 질문이 서면 [_followAim] 이 고른다. [option] 이 -1 이면 [text] 로 답한다.
  void _aimAt(CodexAsk ask, int option, String text, int queued) {
    if (_codexAim != null || !widget.session.canSend) return;
    HapticFeedback.selectionClick();
    widget.session.sendText(_nextQuestion);
    _codexAimTimer?.cancel();
    _codexAimTimer = Timer(_aimFor, () {
      if (mounted) setState(() => _codexAim = null);
    });
    setState(() => _codexAim = (ask: ask, option: option, text: text, left: queued - 1, seen: ''));
  }

  /// 대기열 답 창의 「다음 질문」이자 접힌 대기열을 여는 키(⇧←, xterm 꼴).
  static const _nextQuestion = '\x1b[1;2D';

  /// 창이 열리고 넘어가기를 기다리는 한도 — 넘기는 한 번마다 화면이 한 번 돌아온다.
  static const _aimFor = Duration(seconds: 4);

  void _followAim(PromptMenu menu) {
    final aim = _codexAim;
    if (!mounted || aim == null || !menu.queued) return;
    final shown = '${menu.context.join()}\u0000${menu.title}';
    if (shown == aim.seen) return;
    if (codexAskShown(menu, aim.ask)) {
      _codexAimTimer?.cancel();
      setState(() => _codexAim = null);
      final slot = menu.options.indexWhere((o) => o.input);
      final i = aim.option < 0 ? slot : aim.option;
      // 창이 보기를 다르게 세웠으면(보기 수가 다름) 고르지 않는다 — 화면의 창 카드에서 다시 고른다.
      if (i < 0 || i >= menu.options.length || (aim.option >= 0 && menu.options[i].input)) return;
      _pick(menu, i, text: aim.text);
    } else if (aim.left > 0 && widget.session.canSend) {
      widget.session.sendText(_nextQuestion);
      setState(() => _codexAim = (ask: aim.ask, option: aim.option, text: aim.text, left: aim.left - 1, seen: shown));
    } else {
      _codexAimTimer?.cancel();
      setState(() => _codexAim = null);
    }
  }

  /// 대기열이 걷힌 질문의 답 — 다 고를 때까지 모았다가 입력칸과 같은 길로 한 말로 보낸다.
  Future<void> _answerInChat(List<CodexAsk> open, CodexAsk ask, String answer) async {
    HapticFeedback.selectionClick();
    setState(() {
      _codexChat[ask.key] = answer;
      _codexChatError = null;
    });
    if (open.any((a) => !_codexChat.containsKey(a.key))) return;
    final answers = [for (final a in open) (a, _codexChat[a.key]!)];
    try {
      await _sendText(codexChatAnswer(answers));
      _codexChat.clear();
    } on ServerException catch (e) {
      if (mounted) {
        setState(() {
          _codexChat.remove(ask.key);
          _codexChatError = e.message;
        });
      }
    }
  }

  /// 고른 직후엔 화면이 아직 옛 메뉴를 그리고 있다 — 두 번 누르지 않게 잠깐 접는다.
  static const _menuHoldFor = Duration(milliseconds: 1200);

  void _holdMenu() {
    _heldFrom = _screenMenu;
    _menuHeld = true;
    _holdTimer?.cancel();
    _holdTimer = Timer(_menuHoldFor, () {
      if (mounted) setState(() => _menuHeld = false);
    });
  }

  /// 커서·체크만 다른 같은 창 — 화살표가 먼저 닿고 Enter 가 아직인 사이의 화면이다.
  bool _sameWindow(PromptMenu a, PromptMenu b) => a.title == b.title &&
    a.currentTab == b.currentTab &&
    (widget.pane.harness != 'codex' || listEquals(a.context, b.context)) &&
    a.options.length == b.options.length &&
    a.options.indexed.every((entry) =>
      entry.$2.index == b.options[entry.$1].index && entry.$2.label == b.options[entry.$1].label);

  bool _sameMenu(PromptMenu a, PromptMenu b) => a.title == b.title &&
    a.options.length == b.options.length &&
    a.currentTab == b.currentTab &&
    (widget.pane.harness != 'codex' || listEquals(a.context, b.context)) &&
    a.options.indexed.every((entry) {
      final other = b.options[entry.$1];
      final option = entry.$2;
      return option.index == other.index && option.label == other.label &&
        option.current == other.current && option.checked == other.checked &&
        option.row == other.row;
    });

  PromptMenu? get _menu {
    final menu = _screenMenu;
    if (_menuHeld) {
      final from = _heldFrom;
      if (menu == null || (from != null && _sameWindow(from, menu))) return null;
      _menuHeld = false;
      _holdTimer?.cancel();
    }
    return menu;
  }

  List<String> get _screenRows => [for (final row in widget.session.grid.lines) row.map((r) => r.text).join()];

  PromptMenu? get _screenMenu {
    // 질문 탭의 지금 탭은 배경색으로만 칠해진다 — 그 줄의 칠한 글을 함께 넘긴다.
    final lit = <int, String>{};
    for (final (i, row) in widget.session.grid.lines.indexed) {
      final on = [for (final r in row) if (r.bg is! DefaultColor || r.flags & flagInverse != 0) r.text].join();
      if (on.trim().isNotEmpty) lit[i] = on;
    }
    final menu = parsePromptMenu(_screenRows, lit: lit, codex: widget.pane.harness == 'codex');
    // 화면의 계획 상자는 창 높이에서 잘린다 — mod 가 알린 계획 원문이 더 길면 그것을 싣는다.
    final live = _liveNow;
    if (menu != null && live.live && live.permissions.isNotEmpty &&
        live.permissions.first.tool == 'ExitPlanMode' && menu.options.any((o) => o.input)) {
      final plan = live.permissions.first.lines;
      if (plan.length > menu.context.length) return menu.withContext(['계획', ...plan]);
    }
    return menu;
  }

  /// codex 비동기 질문 카드 — 화면의 창 카드([_MenuCard] + [parsePromptMenu])가 안 선 때. 턴이 도는 동안 대기열에 접힌
  /// 질문은 창을 열어 고르고([_aimAt]), 대기열이 걷힌 질문(턴이 끝남·건너뜀)은 보통 말로 답한다([_answerInChat]).
  Widget? _codexCard(PromptMenu? menu, bool connected, Color accent) {
    if (widget.pane.harness != 'codex' || widget.readOnly || _menuHeld) return null;
    final aim = _codexAim;
    if (menu != null && !(menu.queued && aim != null)) return null;
    final pending = [
      if (_loaded)
        for (final a in _conv.codexPending)
          if (!_codexAnswered.contains(a.key)) a,
    ];
    final queued = connected ? codexQueuedQuestions(_screenRows) : null;
    if (aim != null || queued != null) {
      // 창을 열어 고를 차례 — 누른 카드를 그대로 두고 키는 그린 뒤에 보낸다(build 안에서 보내지 않는다).
      if (menu != null) WidgetsBinding.instance.addPostFrameCallback((_) => _followAim(menu));
      final count = queued ?? aim!.left + 1;
      // 대기열 = 이번 턴에 묻고 아직 안 건너뛴 것 — 기록의 미답 질문 가운데 끝의 그만큼으로 본다.
      final ask = aim?.ask ?? pending.skip(pending.length > count ? pending.length - count : 0).firstOrNull;
      final context = count > 1 ? ['질문 1/$count'] : const <String>[];
      if (ask == null) {
        return _MenuCard(
          menu: PromptMenu('codex 가 답을 기다리는 질문이 $count개 있어요', const [PromptOption(0, '답하기', current: false)],
              context: context),
          accent: accent,
          onPick: (_, _) {
            if (widget.session.canSend) widget.session.sendText(_nextQuestion);
          },
          onDismiss: null,
          onTerminal: widget.onTerminal,
        );
      }
      return _MenuCard(
        key: ValueKey('codex:${ask.key}'),
        menu: codexAskMenu(ask, context: context),
        accent: accent,
        onPick: (i, text) => _aimAt(ask, i < ask.options.length ? i : -1, text, count),
        onDismiss: null,
        onTerminal: widget.onTerminal,
      );
    }
    final open = [for (final a in pending) if (!_codexHidden.contains(a.key)) a];
    if (open.isEmpty || _conv.echoes.isNotEmpty) return null;
    final k = open.indexWhere((a) => !_codexChat.containsKey(a.key));
    if (k < 0) return null;
    final ask = open[k];
    return _MenuCard(
      key: ValueKey('codex:${ask.key}'),
      menu: codexAskMenu(ask, context: open.length > 1 ? ['질문 ${k + 1}/${open.length}'] : const []),
      accent: accent,
      notice: _codexChatError ?? '답 창이 닫혀 고른 답을 말로 보내요',
      onPick: (i, text) => unawaited(_answerInChat(open, ask, i < ask.options.length ? ask.options[i] : text)),
      onDismiss: () => setState(() {
        _codexHidden.addAll(open.map((a) => a.key));
        _codexChat.clear();
      }),
      dismissLabel: '나중에',
      onTerminal: widget.onTerminal,
    );
  }

  @override
  Widget build(BuildContext context) {
    final connected = !widget.readOnly && widget.session.state == TermState.connected;
    final menu = connected ? _menu : null;
    final live = _liveNow;
    final asks = live.live && live.permissions.isNotEmpty;
    // 질문은 허락·거절로 답하는 것이 아니다 — 화면의 선택지를 기다린다.
    final decidable = asks && live.permissions.first.tool != 'AskUserQuestion';
    final accent = widget.pane.kind == 'permission' || asks
        ? StatusStyle.attention
        : widget.accent;
    final held = _menuHeld;
    final cards = <Widget>[
      ConversationAsks(
        pane: widget.pane,
        rows: _loaded ? rows : const [],
        active: widget.active && !widget.readOnly,
        toolsAsked: menu != null || (!connected && decidable) || held,
        onSend: _sendText,
      ),
      if (menu != null && !(menu.queued && _codexAim != null))
        _MenuCard(
          // 다른 창(다른 질문·다른 탭)이면 펼친 줄과 쓰던 글 칸을 새로 시작한다.
          key: ValueKey('${menu.title}\u0000${menu.currentTab}'),
          menu: menu,
          accent: accent,
          reasonFor: [
            for (var i = 0; i < menu.options.length; i++)
              if (live.decisionFor(menu, i)?.$1 == false) menu.options[i].label,
          ].firstOrNull,
          onPick: (i, text) => _pick(menu, i, text: text),
          onTab: (j) => _tab(menu, j),
          onReveal: (up) => _reveal(menu, up: up),
          onDismiss: menu.queued ? null : _dismiss,
          onTerminal: widget.onTerminal,
        )
      // 화면을 아직 못 받았으면 mod 의 요청만으로 묻는다 — 도구와 입력 원문, 허락·거절.
      else if (!connected && decidable && !held)
        _MenuCard(
          menu: PromptMenu(
            '허락할까요?',
            const [
              PromptOption(1, '허락', current: false),
              PromptOption(2, '거절', current: false),
            ],
            context: [toolLabel(live.permissions.first.tool), ...live.permissions.first.lines],
          ),
          accent: accent,
          reasonFor: '거절',
          numbered: false,
          onPick: (i, _) => unawaited(_decide(live.permissions.first, i == 0)),
          onDismiss: null,
          onTerminal: widget.onTerminal,
        ),
      ?_codexCard(menu, connected, accent),
    ];
    if (widget.asksOnly) {
      return Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: cards);
    }
    final cached = !_cached ? null : Padding(
      padding: EdgeInsets.fromLTRB(0, 4 + widget.top, 0, 4),
      child: Text('저장된 대화 · 연결 확인 중', textAlign: TextAlign.center, style: TextStyle(fontSize: Look.sub,
          color: Theme.of(context).colorScheme.onSurfaceVariant)),
    );
    if (widget.bottom case final bottom?) {
      return Stack(
        children: [
          Positioned.fill(child: DismissKeyboard(child: _body(context))),
          if (cached != null) Positioned(top: 0, left: 0, right: 0, child: cached),
          Positioned(
            left: 0,
            right: 0,
            bottom: bottom,
            child: MeasuredHeight(
              onHeight: (h) => setState(() => _cardsH = h),
              child: Column(mainAxisSize: MainAxisSize.min, crossAxisAlignment: CrossAxisAlignment.stretch, children: cards),
            ),
          ),
        ],
      );
    }
    return Column(
      children: [
        ?cached,
        // 고르는 카드가 높아 대화 쪽이 낮아지면 빈 화면 그림이 넘친다 — 카드를 덮어 그리지 않게 자른다.
        Expanded(child: ClipRect(child: DismissKeyboard(child: _body(context)))),
        ...cards,
        // 셸 명령 쪽과 같은 맥락 줄 — 앱바엔 경로가 들어갈 폭이 없다.
        if (widget.pane.cwd.isNotEmpty) ConversationPlace(server: widget.server, pane: widget.pane, session: widget.session),
      ],
    );
  }

  Widget _body(BuildContext context) {
    final theme = Theme.of(context);
    if (!_loaded) {
      return _error == null
          ? const TwinsLoading(label: '대화를 받는 중', size: Look.twinsSmall)
          : _Empty(
              icon: Glyphs.cloud_off_outlined,
              title: '대화를 못 받았어요',
              body: _error!,
              onTerminal: widget.onTerminal,
            );
    }
    final list = rows;
    final pane = widget.pane;
    final live = _liveNow;
    final typing = !widget.readOnly && (pane.isBusy || (live.live && (live.turnOpen || live.compacting)));
    // 기록이 아직 없어도 일하는 중이면 그 줄은 보인다 — 빈 화면이 「쉬는 중」으로 읽혔다.
    if (list.isEmpty && !typing) {
      if (widget.readOnly) return const Center(child: Text('이 저장본에는 표시할 대화가 없어요.'));
      return _Empty(
        icon: Glyphs.forum_outlined,
        title: '아직 대화가 없어요',
        body: !_missing
            ? '말을 걸면 여기에 떠요.'
            : (widget.pane.mirrorOf ?? '').isNotEmpty
            ? '${widget.pane.mirrorOf} 의 거울이라 대화 기록은 그 기계에 있어요. 허브의 ${widget.pane.mirrorOf} 칸에서 열면 보여요.'
            : '이 창에 묶인 대화 기록이 아직 없어요. claude 가 첫 답을 하면 여기에 떠요.',
        onTerminal: widget.onTerminal,
        // 학생 칸의 첫 화면은 그 학생이 선다 — 쌍둥이는 칸 주인이 없는 화면의 얼굴이다.
        art: pane.slug == null || pane.isShell
            ? null
            : StudentStanding(
                server: widget.server,
                slug: pane.slug!,
                machine: pane.machine,
                size: Look.twinsSmall,
              ),
      );
    }
    final Widget face = widget.readOnly ? _Initial(pane.displayName) : StudentFace.of(pane, server: widget.server, size: 30);
    final md = _markdownStyle(theme);
    final extra = typing ? 1 : 0;
    final older = !widget.readOnly && (_olderAvailable || _olderLoading || _olderError != null);
    // 위로 올려 둔 채 새 줄이 붙거나 앞 쪽이 붙으면 손가락 없이도 맨 위 줄의 턴이 바뀐다.
    if (_awayFromBottom) _queuePin();
    return LayoutBuilder(
      builder: (context, box) {
        final maxBubble = box.maxWidth * 0.8;
        return Stack(
          children: [
            ListView.builder(
              controller: _scroll,
              reverse: true,
              keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
              padding: EdgeInsets.fromLTRB(12, 8 + widget.top, 12, 12 + _foot),
              itemCount: list.length + extra + (older ? 1 : 0),
              itemBuilder: (context, i) {
                if (i == list.length + extra) {
                  return _OlderRow(
                    loading: _olderLoading,
                    error: _olderError,
                    onLoad: () => unawaited(_loadOlder()),
                  );
                }
                if (i < extra) {
                  return _Typing(
                    // 하는 중 줄의 학생은 데스크톱 사이드바처럼 얼굴 상자에서 걷는다.
                    face: walkingFace(face, working: !widget.readOnly, server: widget.server, pane: pane, size: 30),
                    accent: widget.accent,
                    detail: live.doing ?? (_promptAfterTools(list) ? pane.busyContext : pane.busyDetail),
                  );
                }
                final at = list.length - 1 - (i - extra);
                final row = list[at];
                final built = _row(context, list, at, face, md, maxBubble);
                if (row is! ChatItem) return built;
                // 늘 같은 꼴로 감싼다 — 반짝일 칸만 감싸면 그 칸 아래가 새로 붙어 그림이 다시 풀린다.
                return KeyedSubtree(
                  key: _rowKeys[row] ??= GlobalKey(),
                  child: _ArrivalFlash(
                    tick: identical(_flash.row, row) ? _flash.tick : 0,
                    color: Theme.of(context).colorScheme.primary,
                    alignment: row is ChatBubble && row.user ? Alignment.centerRight : Alignment.centerLeft,
                    child: built,
                  ),
                );
              },
            ),
            if (widget.top > 0)
              Positioned(left: 0, right: 0, top: 0, height: widget.top + _TopShore.run, child: _TopShore(solid: widget.top)),
            Positioned(
              left: 0,
              right: 0,
              top: widget.top,
              child: AnimatedSwitcher(
                duration: const Duration(milliseconds: 180),
                transitionBuilder: (child, run) => FadeTransition(
                  opacity: run,
                  child: SlideTransition(
                    position: Tween(begin: const Offset(0, -0.25), end: Offset.zero).animate(run),
                    child: child,
                  ),
                ),
                child: switch (_pinned) {
                  final pin? => _PinnedPrompt(
                    key: ObjectKey(pin),
                    bubble: pin,
                    onTap: () => unawaited(_rowToTop(pin)),
                  ),
                  null => const SizedBox.shrink(),
                },
              ),
            ),
            if (_awayFromBottom)
              Positioned(
                right: 8,
                bottom: 8 + _foot,
                child: IconButton(
                  padding: EdgeInsets.zero,
                  onPressed: _toBottom,
                  tooltip: '맨 아래로',
                  icon: GlassDisc(child: Icon(Glyphs.keyboard_arrow_down, size: 20)),
                ),
              ),
          ],
        );
      },
    );
  }

  /// 다른 학생이 넣은 말의 그 학생 색. 카사텀·모르는 이름은 색이 없어 보통 말풍선이다.
  Color? _senderAccent(String? from) {
    final v = from == null ? null : widget.senderAccents[from];
    return v == null ? null : Color(v);
  }

  /// 쪽지를 넣은 학생 얼굴 — 기록엔 이름(`⟦쿠모⟧`)뿐이라 서버가 명부로 이름을 슬러그로 바꿔 그린다.
  /// 모르는 이름(카사텀·커스텀 캐릭터)은 첫 글자.
  Widget _senderFace(String name) => widget.readOnly ? _Initial(name) : ClipOval(
    child: ServerImage(
      server: widget.server,
      uri: widget.server.avatar(name, machine: widget.pane.machine),
      width: 30,
      height: 30,
      fit: BoxFit.cover,
      fallback: _Initial(name),
    ),
  );

  Widget _row(
    BuildContext context,
    List<Object> list,
    int at,
    Widget face,
    MarkdownStyleSheet md,
    double maxBubble,
  ) {
    final row = list[at];
    Object? sender(int j) {
      if (j < 0 || j >= list.length) return null;
      final r = list[j];
      return r is ChatBubble ? (r.mine ? '' : (r.from ?? '\u0000'), r.via) : null;
    }

    final me = sender(at);
    final head = me == null || sender(at - 1) != me;
    final tail = me == null || sender(at + 1) != me;
    return switch (row) {
      ChatBubble b => _Bubble(
        server: widget.server,
        pictures: _pictures,
        machine: widget.pane.machine,
        cwd: widget.pane.cwd,
        bubble: b,
        name: b.from ?? widget.pane.displayName,
        face: b.from == null ? face : _senderFace(b.from!),
        accent: widget.accent,
        sender: _senderAccent(b.from),
        head: head,
        tail: tail,
        maxWidth: maxBubble,
        md: md,
        offline: widget.readOnly,
      ),
      ToolRun r => _ToolRunCard(
        run: r,
        saved: widget.readOnly,
        pictures: _pictures,
        open: _open,
        live: !widget.readOnly && widget.pane.isBusy,
        onToggle: (o) => setState(() {
          if (!_open.remove(o)) _open.add(o);
        }),
      ),
      ChatThinking t => _Fold(
        icon: Glyphs.psychology_outlined,
        label: '생각',
        text: t.text,
        open: _open.contains(t),
        onTap: () => setState(() {
          if (!_open.remove(t)) _open.add(t);
        }),
      ),
      ChatOutput o => _Fold(
        icon: Glyphs.subject,
        label: '출력',
        text: o.text,
        mono: true,
        open: _open.contains(o),
        onTap: () => setState(() {
          if (!_open.remove(o)) _open.add(o);
        }),
      ),
      ChatCommand c => _CommandChip(command: c),
      ChatAnswered a => _AnsweredCard(pairs: a.pairs ?? const []),
      ChatLaunch l => _Note(
        icon: Glyphs.call_split,
        text: '서브에이전트 · ${l.label}',
      ),
      ChatSystem s => _Note(icon: Glyphs.info_outline, text: s.text),
      ChatInterrupted() => _Note(
        icon: Glyphs.stop_circle_outlined,
        text: '작업을 멈췄어요',
      ),
      _ => const SizedBox.shrink(),
    };
  }

  MarkdownStyleSheet _markdownStyle(ThemeData theme) => chatMarkdownStyle(
    theme,
    base: theme.textTheme.bodyMedium!.copyWith(
      fontSize: 15,
      height: 1.5,
      color: theme.colorScheme.onSurface,
    ),
    // 상대 말풍선이 올린 표면색이라 코드 칸은 바탕색으로 떼어 낸다.
    codeBg: theme.scaffoldBackgroundColor,
  );
}


/// 말풍선의 원문 표 — 고르기 메뉴가 고른 글이 걸친 말풍선을 찾는다([selectedBubbleText]).
class _BubbleText {
  _BubbleText(this.text);
  final String text;
}

/// 고른 글이 말풍선 하나 안에 있으면 그 말풍선 원문 — 고르기 메뉴의 「말풍선 복사」. 상대 말은 마크다운 원문
/// 그대로(코드 울타리·링크 주소가 남는다), 그림·소리 표시 블록만 걷는다. [box] 는 [geometry] 의 좌표 칸이다.
/// 여러 말풍선에 걸치면 null — 그때는 메뉴에 안 선다.
String? selectedBubbleText(RenderBox box, SelectionGeometry geometry) {
  final rects = geometry.selectionRects;
  if (!geometry.hasSelection || rects.isEmpty) return null;
  _BubbleText? at(Offset local) {
    final hits = BoxHitTestResult();
    if (!box.hitTest(hits, position: local)) return null;
    for (final e in hits.path) {
      if (e.target case RenderMetaData(metaData: final _BubbleText b)) return b;
    }
    return null;
  }

  final first = at(rects.first.center);
  return first != null && identical(first, at(rects.last.center)) ? first.text : null;
}

/// 위로 올려 보는 동안 맨 위 가운데에 떠 있는 내가 친 말 — 글자 길이만큼의 유리 알약이다. 누르면 그 말풍선으로 굴러 올라간다.
class _PinnedPrompt extends StatelessWidget {
  const _PinnedPrompt({super.key, required this.bubble, required this.onTap});

  final ChatBubble bubble;
  final VoidCallback onTap;

  static final _radius = BorderRadius.circular(18);

  @override
  Widget build(BuildContext context) {
    final ink = Theme.of(context).colorScheme.onSurface;
    final text = bubble.text.trim().replaceAll(RegExp(r'\s*\n\s*'), ' ');
    final pill = Glass(
      radius: _radius,
      thick: true,
      child: Material(
        type: MaterialType.transparency,
        borderRadius: _radius,
        clipBehavior: Clip.antiAlias,
        child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const EdgeInsets.fromLTRB(13, 9, 11, 9),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Flexible(
                  child: Text(
                    text.isNotEmpty ? text : '그림 ${bubble.images.length + bubble.omittedImages}장',
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(fontSize: 13, height: 1.3, fontWeight: FontWeight.w500, color: ink),
                  ),
                ),
                const SizedBox(width: 7),
                Icon(Glyphs.arrow_upward_rounded, size: 13, color: ink.withValues(alpha: 0.6)),
              ],
            ),
          ),
        ),
      ),
    );
    return Semantics(
      button: true,
      label: '그 말로 올라가기',
      // 알약은 낮지만 누르는 자리는 44다.
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 4, 12, 4),
          child: Center(
            heightFactor: 1,
            child: FractionallySizedBox(widthFactor: 0.72, child: Center(heightFactor: 1, child: pill)),
          ),
        ),
      ),
    );
  }
}

/// 이 대화가 어디서 무엇으로 도는가 — 폴더 · 브랜치 · 모델. 앱바엔 경로가 들어갈 폭이 없다. 모델을 누르면 바꾸는 시트가 열린다.
class ConversationPlace extends StatelessWidget {
  const ConversationPlace({super.key, required this.server, required this.pane, required this.session});

  final Server server;
  final Pane pane;
  final TermSession session;

  @override
  Widget build(BuildContext context) => PlaceLine(
    cwd: pane.cwd,
    branch: pane.branch,
    model: pane.modelLabel,
    effort: pane.effortLabel,
    harness: pane.harness,
    colored: true,
    onEngine: session.canSend && !pane.isShell ? () => unawaited(showEngineSheet(context, server: server, pane: pane)) : null,
    style: TextStyle(
      fontFamily: 'TermMono',
      fontFamilyFallback: Look.flowMonoFallback,
      fontSize: Look.sub,
      color: Theme.of(context).colorScheme.onSurfaceVariant,
    ),
  );
}

/// 앱바 뒤의 바탕 — 이름과 상태 줄이 뒤의 글과 겹치지 않게 앱바 높이까지는 거의 막고, 그 밑으로 짧게 스며 끝난다.
class _TopShore extends StatelessWidget {
  const _TopShore({required this.solid});

  final double solid;
  static const run = 18.0;

  @override
  Widget build(BuildContext context) {
    final bg = Theme.of(context).scaffoldBackgroundColor;
    return IgnorePointer(
      child: DecoratedBox(
        decoration: BoxDecoration(
          gradient: LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            colors: [bg, bg.withValues(alpha: 0.95), bg.withValues(alpha: 0)],
            stops: [0, (solid - 6) / (solid + run), 1],
          ),
        ),
      ),
    );
  }
}

/// 떠 있는 입력줄의 바탕 — 대화가 입력창 가운데부터 바탕색으로 스며 그 밑으로는 글이 새어 보이지 않는다. 유리가 아닌
/// 입력줄(안드로이드)은 뒤의 글과 겹치므로 통째로 막는다.
class ComposerShore extends StatelessWidget {
  const ComposerShore({super.key, required this.child});

  final Widget child;

  @override
  Widget build(BuildContext context) {
    final bg = Theme.of(context).scaffoldBackgroundColor;
    return DecoratedBox(
      decoration: isApple(context)
          ? BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: [bg.withValues(alpha: 0), bg.withValues(alpha: 0), bg.withValues(alpha: 0.85), bg],
                stops: const [0, 0.25, 0.62, 0.8],
              ),
            )
          : BoxDecoration(color: bg),
      child: child,
    );
  }
}

/// 이동해 도착한 칸을 한 번 반짝인다 — 옅은 띠가 번졌다 사라지고 말풍선이 살짝 부푼다. [tick] 이 오를 때만 돈다.
class _ArrivalFlash extends StatefulWidget {
  const _ArrivalFlash({required this.tick, required this.color, required this.alignment, required this.child});

  final int tick;
  final Color color;
  final Alignment alignment;
  final Widget child;

  @override
  State<_ArrivalFlash> createState() => _ArrivalFlashState();
}

class _ArrivalFlashState extends State<_ArrivalFlash> with SingleTickerProviderStateMixin {
  AnimationController? _run;

  static final _glow = TweenSequence<double>([
    TweenSequenceItem(tween: Tween(begin: 0.0, end: 1.0).chain(CurveTween(curve: Curves.easeOut)), weight: 15),
    TweenSequenceItem(tween: ConstantTween(1.0), weight: 30),
    TweenSequenceItem(tween: Tween(begin: 1.0, end: 0.0).chain(CurveTween(curve: Curves.easeIn)), weight: 55),
  ]);
  static final _swell = TweenSequence<double>([
    TweenSequenceItem(tween: Tween(begin: 1.0, end: 1.035).chain(CurveTween(curve: Curves.easeOut)), weight: 18),
    TweenSequenceItem(tween: Tween(begin: 1.035, end: 1.0).chain(CurveTween(curve: Curves.easeInOut)), weight: 22),
    TweenSequenceItem(tween: ConstantTween(1.0), weight: 60),
  ]);

  @override
  void initState() {
    super.initState();
    if (widget.tick > 0) _play();
  }

  @override
  void didUpdateWidget(_ArrivalFlash old) {
    super.didUpdateWidget(old);
    if (widget.tick > 0 && widget.tick != old.tick) _play();
  }

  void _play() {
    final run = _run ??= AnimationController(vsync: this, duration: const Duration(milliseconds: 1200))
      ..addListener(() => setState(() {}));
    run.forward(from: 0);
  }

  @override
  void dispose() {
    _run?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final t = _run?.value ?? 1;
    final glow = _run == null || !_run!.isAnimating ? 0.0 : _glow.transform(t);
    final swell = _run == null || !_run!.isAnimating ? 1.0 : _swell.transform(t);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: widget.color.withValues(alpha: 0.2 * glow),
        borderRadius: BorderRadius.circular(Look.radius),
      ),
      child: Transform.scale(scale: swell, alignment: widget.alignment, child: widget.child),
    );
  }
}

class _Bubble extends StatelessWidget {
  const _Bubble({
    required this.server,
    required this.pictures,
    this.machine,
    required this.cwd,
    required this.bubble,
    required this.name,
    required this.face,
    required this.accent,
    this.sender,
    required this.head,
    required this.tail,
    required this.maxWidth,
    required this.md,
    this.offline = false,
  });

  final Server server;
  final String? machine;
  final String cwd;
  final ChatBubble bubble;
  final String name;
  final Widget? face;
  final Color accent;

  /// 다른 학생이 넣은 말이면 그 학생 색 — 말풍선 바탕과 이름표를 그 색으로.
  final Color? sender;
  final bool head;
  final bool tail;
  final double maxWidth;
  final MarkdownStyleSheet md;
  final bool offline;
  final ChatPictures pictures;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final mine = bubble.mine;
    final queued = mine && bubble.queued;
    final ink = queued ? scheme.onSurface : SpeechBubble.ink(context, mine: mine);
    final text = bubble.text;
    final shown = offline ? [for (final p in bubble.images) if (p.bytes != null) p] : bubble.images;
    final missing = bubble.omittedImages + bubble.images.length - shown.length;
    void onLink(String href) => offline
        ? ScaffoldMessenger.of(context).showSnackBar(const SnackBar(content: Text('외부 파일과 링크는 이 텍스트 저장본에 포함되지 않아요.')))
        : showResultLink(context, server, href, cwd: cwd, machine: machine);
    final content = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (final p in shown)
          Padding(
            padding: const EdgeInsets.only(bottom: 6),
            child: ChatPictureView(picture: p, pictures: pictures, label: '보낸 사진', height: 200),
          ),
        if (missing > 0) Text('이미지 $missing장 · ${offline ? '저장본에 포함되지 않음' : 'PC에서 볼 수 있어요'}', style: TextStyle(fontSize: Look.sub, color: ink)),
        if (text.isNotEmpty)
          mine
              ? LinkedText(
                  text,
                  style: TextStyle(fontSize: Look.body, height: 1.45, color: ink),
                  onLink: onLink,
                )
              : InlineResultBody(
                  server: server, machine: machine, text: text, style: md,
                  offline: offline,
                  onLink: onLink,
                ),
      ],
    );
    final bubbleBox = SpeechBubble(
      mine: mine,
      maxWidth: maxWidth,
      // 예약은 아직 안 간 말 — 강조색 대신 주의색 옅은 바탕(경고 띠와 같은 옅기).
      fill: queued
          ? Color.alphaBlend(
              StatusStyle.attention.withValues(alpha: Look.dangerTint),
              theme.scaffoldBackgroundColor,
            )
          : !mine && sender != null
          ? senderFill(context, sender!)
          : null,
      child: content,
    );
    final box = text.isEmpty
        ? bubbleBox
        : MetaData(
            metaData: _BubbleText(mine ? text : withoutInlineResults(text)),
            child: bubbleBox,
          );
    final clock = !tail
        ? null
        : bubble.sending
        ? '보내는 중'
        : bubble.at != null
        ? _clock(bubble.at!)
        : null;
    final meta = theme.textTheme.labelSmall?.copyWith(
      color: scheme.onSurfaceVariant,
    );
    if (mine) {
      return Padding(
        padding: EdgeInsets.only(top: head ? 10 : 3),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.end,
          children: [
            if (queued && head)
              Padding(
                padding: const EdgeInsets.only(bottom: 3, right: 3),
                child: Text(
                  '예약 · 대기 중',
                  style: theme.textTheme.labelMedium?.copyWith(color: StatusStyle.attention),
                ),
              ),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                if (clock != null) ...[
                  Text(clock, style: meta),
                  const SizedBox(width: 5),
                ],
                // 아직 기록에 안 닿은 말 — 간 말과 같은 자리에 조금 옅게.
                Flexible(child: bubble.sending ? Opacity(opacity: 0.7, child: box) : box),
              ],
            ),
          ],
        ),
      );
    }
    return Padding(
      padding: EdgeInsets.only(top: head ? 10 : 3),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          SizedBox(width: 30, child: tail ? face ?? _Initial(name) : null),
          const SizedBox(width: 8),
          Flexible(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                if (head)
                  Padding(
                    padding: const EdgeInsets.only(left: 3, bottom: 3),
                    child: Text.rich(
                      TextSpan(
                        text: name,
                        style: theme.textTheme.labelMedium?.copyWith(
                          color: sender == null ? accent : enforceContrast(sender!, theme.scaffoldBackgroundColor, 4.5),
                        ),
                        children: [
                          if (bubble.via != null)
                            TextSpan(
                              text: ' · ${bubble.via}',
                              style: theme.textTheme.labelMedium?.copyWith(color: scheme.onSurfaceVariant),
                            ),
                        ],
                      ),
                    ),
                  ),
                Row(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [
                    Flexible(child: box),
                    if (clock != null) ...[
                      const SizedBox(width: 5),
                      Text(clock, style: meta),
                    ],
                  ],
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  static String _clock(DateTime t) =>
      '${t.hour.toString().padLeft(2, '0')}:${t.minute.toString().padLeft(2, '0')}';
}

/// 얼굴 없는 발신자(학생끼리 쪽지) — 이름 첫 글자.
class _Initial extends StatelessWidget {
  const _Initial(this.name);
  final String name;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return CircleAvatar(
      radius: 15,
      backgroundColor: scheme.surfaceContainerHighest,
      child: Text(
        name.isEmpty ? '?' : name.characters.first,
        style: TextStyle(fontSize: 13, color: scheme.onSurfaceVariant),
      ),
    );
  }
}

class _ToolRunCard extends StatelessWidget {
  const _ToolRunCard({
    required this.run,
    required this.saved,
    required this.pictures,
    required this.open,
    required this.live,
    required this.onToggle,
  });

  final ToolRun run;
  final bool saved;
  final ChatPictures pictures;
  final Set<Object> open;

  /// 학생이 아직 움직이는가 — 결과 없는 도구에 도는 표시를 달지 말지.
  final bool live;
  final ValueChanged<Object> onToggle;

  /// 이보다 많으면 접어 두고 끝의 둘만 보인다.
  static const _fold = 3;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final tools = run.tools;
    final key = tools.first;
    final expanded = tools.length <= _fold || open.contains(key);
    final shown = expanded ? tools : tools.sublist(tools.length - 2);
    return Padding(
      padding: const EdgeInsets.only(top: 8, left: 38),
      child: DecoratedBox(
        decoration: TwinTone.of(context).plate(Look.corners),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (tools.length > _fold)
              InkWell(
                onTap: () => onToggle(key),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minHeight: Look.tap),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    child: Row(
                      children: [
                        Icon(
                          expanded ? Glyphs.expand_less : Glyphs.expand_more,
                          size: 18,
                          color: scheme.onSurfaceVariant,
                        ),
                        const SizedBox(width: 6),
                        Text(
                          expanded
                              ? '도구 ${tools.length}개'
                              : '도구 ${tools.length}개 · 앞의 ${tools.length - 2}개 접힘',
                          style: theme.textTheme.labelMedium?.copyWith(
                            color: scheme.onSurfaceVariant,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            for (final t in shown)
              _ToolRow(
                tool: t,
                open: open.contains(t),
                live: live,
                onTap: t.result == null || t.result!.trim().isEmpty
                    ? null
                    : () => onToggle(t),
              ),
            // 접힌 도구의 그림도 보인다 — 무엇을 보고 한 말인지가 그림에 있다.
            _ToolPictures(
              images: [for (final t in tools) ...t.images],
              pictures: pictures,
              omitted: tools.fold(0, (sum, t) => sum + t.omittedImages),
              saved: saved,
            ),
          ],
        ),
      ),
    );
  }
}

/// 도구가 연 그림들 — 한 장이면 크게, 여럿이면 옆으로 미는 줄. 누르면 크게 본다.
class _ToolPictures extends StatelessWidget {
  const _ToolPictures({required this.images, required this.pictures, required this.omitted, required this.saved});

  final List<ChatPicture> images;
  final ChatPictures pictures;
  final int omitted;

  /// 저장해 둔 대화인가.
  final bool saved;

  static const _alone = 220.0, _row = 132.0;

  Widget _view(ChatPicture p, double height, {bool exact = false}) => ChatPictureView(
    picture: p, pictures: pictures, label: '도구가 연 그림', height: height, exact: exact,
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    // 자리만 아는 그림은 원본 PC 에 물어야 나온다 — 저장본에서는 셈으로만 말한다.
    final shown = saved ? [for (final p in images) if (p.bytes != null) p] : images;
    final missing = omitted + images.length - shown.length;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (shown.length == 1)
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 2, 10, 10),
            child: Align(alignment: Alignment.centerLeft, child: _view(shown.single, _alone)),
          )
        else if (shown.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: 2, bottom: 10),
            child: SizedBox(
              height: _row,
              child: ListView.separated(
                scrollDirection: Axis.horizontal,
                padding: const EdgeInsets.symmetric(horizontal: 10),
                itemCount: shown.length,
                separatorBuilder: (_, _) => const SizedBox(width: 6),
                itemBuilder: (context, i) => _view(shown[i], _row, exact: true),
              ),
            ),
          ),
        if (missing > 0)
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 0, 10, 8),
            child: Text(
              '그림 $missing장${shown.isEmpty ? '' : ' 더'} · ${saved ? '저장본에 포함되지 않음' : 'PC에서 볼 수 있어요'}',
              style: theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant),
            ),
          ),
      ],
    );
  }
}

/// 도구 이름의 그림 — 대화의 도구 줄과 칸 정보가 같이 쓴다.
IconData toolIcon(String name) => switch (name) {
  'Bash' || 'shell' || 'exec_command' || 'BashOutput' => Glyphs.terminal,
  'Read' => Glyphs.description_outlined,
  'Edit' ||
  'MultiEdit' ||
  'Write' ||
  'NotebookEdit' ||
  'apply_patch' => Glyphs.edit_outlined,
  'Grep' || 'Glob' || 'ToolSearch' => Glyphs.search,
  'WebFetch' || 'WebSearch' => Glyphs.public,
  _ when name.startsWith('Task') || name == 'TodoWrite' => Glyphs.checklist,
  _ => Glyphs.build_outlined,
};

class _ToolRow extends StatelessWidget {
  const _ToolRow({
    required this.tool,
    required this.open,
    required this.live,
    this.onTap,
  });

  final ChatTool tool;
  final bool open;
  final bool live;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final dim = scheme.onSurfaceVariant;
    final Widget trail;
    if (tool.error) {
      trail = Icon(Glyphs.error_outline, size: 16, color: scheme.error);
    } else if (!tool.done && live) {
      trail = const SizedBox(
        width: 14,
        height: 14,
        child: CircularProgressIndicator.adaptive(strokeWidth: 2),
      );
    } else {
      trail = const SizedBox.shrink();
    }
    final result = tool.result ?? '';
    return InkWell(
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Icon(toolIcon(tool.name), size: 16, color: dim),
                const SizedBox(width: 8),
                Text(
                  toolLabel(tool.name),
                  style: const TextStyle(
                    fontFamily: 'TermMono',
                    fontFamilyFallback: Look.flowMonoFallback,
                    fontSize: Look.chip,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    tool.summary,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall?.copyWith(color: dim),
                  ),
                ),
                const SizedBox(width: 6),
                trail,
              ],
            ),
            if (open && result.trim().isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: Text(
                  _clip(stripAnsi(result).trim()),
                  style: TextStyle(
                    fontFamily: 'TermMono',
                    fontFamilyFallback: Look.flowMonoFallback,
                    fontSize: Look.chip,
                    height: 1.35,
                    color: tool.error ? scheme.error : scheme.onSurface,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  /// 결과가 수천 줄이면 폰이 멈춘다 — 앞 40줄만.
  static String _clip(String s) {
    final lines = s.split('\n');
    if (lines.length <= 40 && s.length <= 4000) return s;
    final head = lines.take(40).join('\n');
    final cut = head.length > 4000 ? head.substring(0, 4000) : head;
    return '$cut\n… (${lines.length}줄 중 앞부분)';
  }
}

/// 접어 두는 칸 — 생각·명령 출력.
class _Fold extends StatelessWidget {
  const _Fold({
    required this.icon,
    required this.label,
    required this.text,
    required this.open,
    required this.onTap,
    this.mono = false,
  });

  final IconData icon;
  final String label;
  final String text;
  final bool open;
  final VoidCallback onTap;
  final bool mono;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dim = theme.colorScheme.onSurfaceVariant;
    final first = text.split('\n').first;
    return Padding(
      padding: const EdgeInsets.only(top: 8, left: 38),
      child: InkWell(
        onTap: onTap,
        borderRadius: Look.corners,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: Look.tap),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 6),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Row(
                  children: [
                    Icon(icon, size: 16, color: dim),
                    const SizedBox(width: 6),
                    Text(
                      label,
                      style: theme.textTheme.labelMedium?.copyWith(
                        color: dim,
                        fontWeight: FontWeight.w600,
                      ),
                    ),
                    const SizedBox(width: 8),
                    if (!open)
                      Expanded(
                        child: Text(
                          first,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: dim,
                          ),
                        ),
                      ),
                  ],
                ),
                if (open)
                  Padding(
                    padding: const EdgeInsets.only(top: 4, left: 22),
                    child: Text(
                      text,
                      style: mono
                          ? TextStyle(
                              fontFamily: 'TermMono',
                              fontFamilyFallback: Look.flowMonoFallback,
                              fontSize: Look.chip,
                              height: 1.35,
                              color: dim,
                            )
                          : theme.textTheme.bodySmall?.copyWith(
                              color: dim,
                              fontStyle: FontStyle.italic,
                              height: 1.45,
                            ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _CommandChip extends StatelessWidget {
  const _CommandChip({required this.command});
  final ChatCommand command;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final c = command;
    final text = c.name == '!'
        ? '! ${c.args}'
        : [c.name, c.args].where((s) => s.isNotEmpty).join(' ');
    return Padding(
      padding: const EdgeInsets.only(top: 10),
      child: Align(
        alignment: Alignment.centerRight,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
          decoration: ShapeDecoration(
            shape: const StadiumBorder(),
            color: scheme.primary.withValues(alpha: 0.16),
          ),
          child: Text(
            text,
            style: TextStyle(
              fontFamily: 'TermMono',
              fontFamilyFallback: Look.flowMonoFallback,
              fontSize: Look.sub,
              color: scheme.onSurface,
            ),
          ),
        ),
      ),
    );
  }
}

class _AnsweredCard extends StatelessWidget {
  const _AnsweredCard({required this.pairs});
  final List<(String, String)> pairs;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.only(top: 10, left: 38),
      child: Container(
        padding: const EdgeInsets.all(10),
        decoration: TwinTone.of(context).plate(Look.corners),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Text(
              '질문에 답함',
              style: theme.textTheme.labelSmall?.copyWith(
                color: scheme.onSurfaceVariant,
                fontWeight: FontWeight.w600,
              ),
            ),
            for (final (q, a) in pairs) ...[
              const SizedBox(height: 6),
              Text(q, style: theme.textTheme.bodySmall),
              const SizedBox(height: 2),
              Text(
                a,
                style: theme.textTheme.bodyMedium?.copyWith(
                  color: scheme.primary,
                  fontWeight: FontWeight.w600,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

/// 가운데 흐린 한 줄 — 압축·오류·중단·서브에이전트.
class _Note extends StatelessWidget {
  const _Note({required this.icon, required this.text});
  final IconData icon;
  final String text;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dim = theme.colorScheme.onSurfaceVariant;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 10),
      child: Row(
        mainAxisAlignment: MainAxisAlignment.center,
        children: [
          Icon(icon, size: 14, color: dim),
          const SizedBox(width: 5),
          Flexible(
            child: Text(
              text,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelSmall?.copyWith(color: dim),
            ),
          ),
        ],
      ),
    );
  }
}

/// 받은 꼬리보다 앞에 대화가 더 있을 때 목록 맨 위 줄 — 닿으면 저절로 받고, 실패하면 까닭과 다시 받기.
class _OlderRow extends StatelessWidget {
  const _OlderRow({required this.loading, required this.error, required this.onLoad});
  final bool loading;
  final String? error;
  final VoidCallback onLoad;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dim = theme.colorScheme.onSurfaceVariant;
    final style = TextStyle(fontSize: Look.sub, color: dim);
    if (loading) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 12),
        child: Row(
          mainAxisAlignment: MainAxisAlignment.center,
          children: [
            SizedBox.square(dimension: 14, child: CircularProgressIndicator.adaptive(strokeWidth: 2, valueColor: AlwaysStoppedAnimation(dim))),
            const SizedBox(width: 8),
            Text('앞 대화를 받는 중', style: style),
          ],
        ),
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Column(
        children: [
          if (error != null)
            Text(error!, textAlign: TextAlign.center, maxLines: 3, overflow: TextOverflow.ellipsis, style: style),
          TextButton.icon(
            style: TextButton.styleFrom(minimumSize: const Size(0, Look.tap)),
            onPressed: onLoad,
            icon: Icon(Glyphs.expand_less, size: Look.iconSize),
            label: Text(error == null ? '앞 대화 보기' : '다시 받기'),
          ),
        ],
      ),
    );
  }
}

class _Typing extends StatelessWidget {
  const _Typing({required this.face, required this.accent, this.detail});
  final Widget face;
  final Color accent;

  /// 「하는 중」 뒤의 사정 — 지금 도는 도구·백그라운드.
  final String? detail;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final style = theme.textTheme.labelMedium;
    // 흐린 한 줄은 일하는지 안 보였다 — 도구 묶음과 같은 판에 학생색 「하는 중」을 세운다.
    return Padding(
      padding: const EdgeInsets.only(top: 12),
      child: Row(
        children: [
          SizedBox(width: 30, child: face),
          const SizedBox(width: 8),
          Flexible(
            child: Container(
              constraints: const BoxConstraints(minHeight: Look.tap),
              padding: const EdgeInsets.symmetric(horizontal: 12),
              decoration: TwinTone.of(context).plate(Look.corners),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  PulseDot(color: accent, size: 8),
                  const SizedBox(width: 8),
                  Text(
                    '하는 중',
                    style: style?.copyWith(color: accent, fontWeight: FontWeight.w600),
                  ),
                  if (detail != null && detail!.isNotEmpty) ...[
                    Text('  ·  ', style: style?.copyWith(color: scheme.onSurfaceVariant)),
                    Flexible(
                      child: Text(
                        detail!,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: style?.copyWith(color: scheme.onSurfaceVariant),
                      ),
                    ),
                  ],
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _Empty extends StatelessWidget {
  const _Empty({
    required this.icon,
    required this.title,
    required this.body,
    required this.onTerminal,
    this.art,
  });

  final IconData icon;
  final String title;
  final String body;
  final VoidCallback onTerminal;

  /// 서 있는 그림. 없으면 쌍둥이.
  final Widget? art;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dim = theme.colorScheme.onSurfaceVariant;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(32),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            // 빈·실패 화면은 서 있는 쌍둥이(design.md 「쌍둥이 결」). 뜻 아이콘은 제목 앞에 작게.
            ExcludeSemantics(child: art ?? const TwinsStage(t: 0, size: Look.twinsSmall)),
            const SizedBox(height: 12),
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(icon, size: Look.iconSize, color: dim),
                const SizedBox(width: 6),
                Flexible(child: Text(title, style: theme.textTheme.titleSmall)),
              ],
            ),
            const SizedBox(height: 6),
            Text(
              body,
              textAlign: TextAlign.center,
              style: theme.textTheme.bodySmall?.copyWith(color: dim),
            ),
            const SizedBox(height: 16),
            OutlinedButton.icon(
              onPressed: onTerminal,
              icon: Icon(Glyphs.terminal, size: 18),
              label: const Text('터미널로 보기'),
            ),
          ],
        ),
      ),
    );
  }
}

/// 화면에 뜬 선택 메뉴 — 입력줄 바로 위에 붙어 대화를 읽다가 엄지로 고른다.
class _MenuCard extends StatefulWidget {
  const _MenuCard({
    super.key,
    required this.menu,
    required this.accent,
    required this.onPick,
    required this.onDismiss,
    required this.onTerminal,
    this.onTab,
    this.onReveal,
    this.reasonFor,
    this.numbered = true,
    this.notice,
    this.dismissLabel = '취소 (esc)',
  });

  final PromptMenu menu;
  final Color accent;

  /// 고른 선택지 차례와 글 칸에 쓴 글(글 칸이 아니면 빈 글).
  final void Function(int i, String text) onPick;

  /// 질문 탭 옮기기. 지금 탭을 모르면 탭은 보이기만 한다.
  final ValueChanged<int>? onTab;

  /// 굴러 숨은 선택지 쪽으로 커서 옮기기 — true 면 위.
  final ValueChanged<bool>? onReveal;
  final VoidCallback? onDismiss;
  final VoidCallback onTerminal;

  /// 거절 선택지 이름 — 그것을 mod 결정으로 보내 입력칸 글이 까닭이 된다.
  final String? reasonFor;
  final bool numbered;

  /// 단추 밑 한 줄 — 답이 어디로 가는지나 못 보낸 까닭.
  final String? notice;
  final String dismissLabel;

  /// 처음 펴는 창 안 줄 상한(데스크톱 `CTX_MAX`) — 그 뒤는 「N줄 더 보기」로 접었다가 누르면 다 편다.
  static const _contextMax = 8;

  @override
  State<_MenuCard> createState() => _MenuCardState();
}

class _MenuCardState extends State<_MenuCard> {
  bool _expanded = false;
  final _typed = TextEditingController();

  @override
  void dispose() {
    _typed.dispose();
    super.dispose();
  }

  void _answer(int i) {
    final text = _typed.text.trim();
    if (text.isEmpty) return;
    widget.onPick(i, text);
    _typed.clear();
  }

  String _label(PromptOption o) => widget.numbered && o.index > 0 ? '${o.index}. ${o.label}' : o.label;

  Widget _box(bool checked, Color accent, ColorScheme scheme) => Padding(
        padding: const EdgeInsets.only(right: 8),
        child: Icon(
          checked ? Glyphs.check_box : Glyphs.check_box_outline_blank,
          size: Look.iconSize,
          color: checked ? accent : scheme.onSurfaceVariant,
        ),
      );

  @override
  Widget build(BuildContext context) {
    final menu = widget.menu;
    final accent = widget.accent;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final mono = TextStyle(
      fontFamily: 'TermMono',
      fontSize: Look.sub,
      height: 1.4,
      color: scheme.onSurfaceVariant,
    );
    final all = menu.context;
    final folded = !_expanded && all.length > _MenuCard._contextMax;
    final lines = folded ? all.take(_MenuCard._contextMax - 1).toList() : all;
    final media = MediaQuery.of(context);
    final note = theme.textTheme.bodySmall?.copyWith(color: scheme.onSurfaceVariant);
    final canTab = widget.onTab != null && menu.currentTab >= 0;
    return Container(
      // 글 칸을 누르면 자판이 올라온다 — 자판을 뺀 높이로 재야 대화가 다 가려지지 않는다.
      constraints: BoxConstraints(
        maxHeight: (media.size.height - media.viewInsets.bottom) * 0.45,
      ),
      margin: const EdgeInsets.fromLTRB(12, 0, 12, 6),
      child: AskGlass(edge: accent, child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(12, 10, 12, 4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (menu.tabs.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Wrap(
                  spacing: 6,
                  children: [
                    for (final (j, t) in menu.tabs.indexed)
                      _TabChip(
                        tab: t,
                        accent: accent,
                        onTap: canTab && !t.current ? () => widget.onTab!(j) : null,
                      ),
                  ],
                ),
              ),
            // TUI 창 안의 줄 그대로 — 머리(도구·질문 이름)는 굵게, 원문은 고정폭으로.
            for (final (i, line) in lines.indexed)
              Text(
                line,
                style: i == 0
                    ? theme.textTheme.titleSmall?.copyWith(fontWeight: FontWeight.w600)
                    : mono,
              ),
            if (folded)
              Align(
                alignment: Alignment.centerLeft,
                child: TextButton(
                  onPressed: () => setState(() => _expanded = true),
                  child: Text('${all.length - lines.length}줄 더 보기'),
                ),
              ),
            if (lines.isNotEmpty) const SizedBox(height: 8),
            if (menu.title.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 8),
                child: Text(
                  menu.title,
                  style: lines.isEmpty
                      ? theme.textTheme.titleSmall?.copyWith(fontWeight: FontWeight.w600)
                      : theme.textTheme.bodyMedium,
                ),
              ),
            // 「더 보기」는 숨은 자리에 — 굴러가는 칸 밖에 남은 「Chat about this」 앞이 숨을 수 있다.
            for (final (i, o) in menu.options.indexed) ...[
              if (widget.onReveal != null && o.row - 1 == menu.hiddenAbove) _reveal(up: true),
              Padding(
                padding: const EdgeInsets.only(bottom: 6),
                child: o.input ? _inputRow(i, o, accent, scheme) : _optionRow(i, o, accent, scheme, note),
              ),
              if (widget.onReveal != null && o.row + 1 == menu.hiddenBelow) _reveal(up: false),
            ],
            if (widget.reasonFor != null)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Text('「${widget.reasonFor}」는 입력칸에 쓴 글을 까닭으로 함께 보내요', style: note),
              ),
            if (widget.notice != null)
              Padding(
                padding: const EdgeInsets.only(bottom: 4),
                child: Text(widget.notice!, style: note),
              ),
            Row(
              children: [
                if (widget.onDismiss != null)
                  TextButton(onPressed: widget.onDismiss, child: Text(widget.dismissLabel)),
                const Spacer(),
                TextButton(
                  onPressed: widget.onTerminal,
                  child: const Text('터미널에서 보기'),
                ),
              ],
            ),
          ],
        ),
      )),
    );
  }

  Widget _optionRow(int i, PromptOption o, Color accent, ColorScheme scheme, TextStyle? note) => Semantics(
        checked: o.checked,
        child: OutlinedButton(
          onPressed: () => widget.onPick(i, ''),
          style: OutlinedButton.styleFrom(
            minimumSize: const Size.fromHeight(Look.buttonH),
            alignment: Alignment.centerLeft,
            side: BorderSide(color: o.current ? accent : scheme.outline),
          ),
          child: Row(
            children: [
              if (o.checked != null) _box(o.checked!, accent, scheme),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      _label(o),
                      style: TextStyle(
                        fontSize: Look.body,
                        color: o.current ? accent : scheme.onSurface,
                        fontWeight: o.current ? FontWeight.w600 : null,
                      ),
                    ),
                    if (o.note.isNotEmpty) Text(o.note, style: note),
                  ],
                ),
              ),
            ],
          ),
        ),
      );

  /// 글을 쳐서 답하는 칸 — 단추로 두면 빈 Enter 가 가서 질문 전체가 거절된다.
  Widget _inputRow(int i, PromptOption o, Color accent, ColorScheme scheme) => Row(
        children: [
          if (o.checked != null) _box(o.checked!, accent, scheme),
          Expanded(
            child: TextField(
              controller: _typed,
              minLines: 1,
              maxLines: 3,
              textInputAction: TextInputAction.send,
              onSubmitted: (_) => _answer(i),
              style: const TextStyle(fontSize: Look.body),
              decoration: InputDecoration(
                hintText: _label(o),
                enabledBorder: o.current
                    ? OutlineInputBorder(borderRadius: Look.corners, borderSide: BorderSide(color: accent))
                    : null,
                suffixIcon: ValueListenableBuilder(
                  valueListenable: _typed,
                  builder: (context, value, _) => IconButton(
                    tooltip: '이 글로 답하기',
                    onPressed: value.text.trim().isEmpty ? null : () => _answer(i),
                    icon: Icon(Glyphs.arrow_upward, size: Look.iconSize),
                  ),
                ),
              ),
            ),
          ),
        ],
      );

  Widget _reveal({required bool up}) => Align(
        alignment: Alignment.centerLeft,
        child: TextButton.icon(
          onPressed: () => widget.onReveal!(up),
          icon: Icon(up ? Glyphs.keyboard_arrow_up : Glyphs.keyboard_arrow_down, size: Look.iconSize),
          label: Text(up ? '위 선택지 더 보기' : '아래 선택지 더 보기'),
        ),
      );
}

/// 질문 탭 하나 — 보이는 알약은 낮아도 누름 영역은 44.
class _TabChip extends StatelessWidget {
  const _TabChip({required this.tab, required this.accent, required this.onTap});
  final PromptTab tab;
  final Color accent;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final on = tab.current;
    return Semantics(
      button: onTap != null,
      selected: on,
      child: InkWell(
        onTap: onTap,
        borderRadius: Look.corners,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: Look.tap, minWidth: Look.tap),
          child: Center(
            widthFactor: 1,
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: Look.chipPadX + 2, vertical: 4),
              decoration: BoxDecoration(
                color: on ? accent.withValues(alpha: 0.18) : null,
                border: Border.all(color: on ? accent : scheme.outline),
                borderRadius: BorderRadius.circular(Look.radiusSm),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (tab.done)
                    Padding(
                      padding: const EdgeInsets.only(right: 4),
                      child: Icon(Glyphs.check, size: 14, color: accent),
                    ),
                  Text(
                    tab.label,
                    style: TextStyle(
                      fontSize: Look.sub,
                      color: on ? accent : scheme.onSurface,
                      fontWeight: on ? FontWeight.w600 : null,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// 다른 학생이 넣은 말풍선 바탕 — 그 학생 색을 화면 바탕에 어두우면 24%, 밝으면 16% 섞는다.
/// 선생님 말과 학생끼리 주고받은 말이 같은 회색이라 누가 넣은 말인지 이름표를 읽어야 갈렸다. 데스크톱 tell 띠(18%·10%)
/// 보다 진한 까닭: 폰 상대 말풍선은 푸른 기운 도는 표면색이라 10% 로는 학생 색이 그 푸른빛에 묻혀 다른 색으로 읽혔다.
Color senderFill(BuildContext context, Color sender) {
  final theme = Theme.of(context);
  final dark = theme.brightness == Brightness.dark;
  return Color.alphaBlend(sender.withValues(alpha: dark ? 0.24 : 0.16), theme.scaffoldBackgroundColor);
}
