import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../background_grace.dart';
import '../contrast.dart';
import '../grid.dart';
import '../grid_canvas.dart';
import '../file_link.dart';
import '../look.dart';
import '../server.dart';
import '../shell_blocks.dart';
import '../status_style.dart';
import '../term_session.dart';
import '../theme_prefs.dart';
import '../twins_loading.dart';
import 'controls.dart';
import 'shell_tree_sheet.dart';
import '../glyphs.dart';

/// 셸 칸을 「명령 + 결과」 카드로 — 데스크톱 원본이 모은 OSC 133 구간(`/term/blocks`)을
/// 폰 폭으로 다시 접어 보인다. 원본 칸 크기는 안 건드린다(`docs/mirror-render.md`).
/// 셸 통합이 없거나 전체 화면 프로그램이 도는 동안은 원본 격자를 줄여 보기만 한다.
/// 치수는 `docs/design.md` 「거울 셸 명령 묶음」.
class ShellBlocksView extends StatefulWidget {
  const ShellBlocksView({
    super.key,
    required this.server,
    required this.pane,
    required this.session,
    required this.onTerminal,
    this.onCommand,
    this.onDraft,
    this.input,
    this.bottomTick = 0,
    this.active = true,
  });

  final Server server;
  final Pane pane;
  final TermSession session;
  final VoidCallback onTerminal;

  /// 명령 한 줄을 이 셸에 보낸다(입력칸에 쓰던 글은 건드리지 않는다) — 폴더 고리·다시 실행·시작 칩.
  final Future<void> Function(String command)? onCommand;

  /// 입력칸을 이 글로 채운다(보내지 않는다) — 추천 칩·카드 명령 누르기. 고쳐서 보낸다.
  final ValueChanged<String>? onDraft;

  /// 명령 입력칸 — 치는 동안 칩 줄이 이어질 후보(지난 명령·폴더 이름)로 바뀐다.
  final TextEditingController? input;

  /// 보낼 때마다 오른다 — 맨 아래로 내려간다.
  final int bottomTick;

  /// 보이는 동안만 받는다.
  final bool active;

  @override
  State<ShellBlocksView> createState() => _ShellBlocksViewState();
}

/// 끝난 결과가 이 줄을 넘으면 앞 [_head]·뒤 [_tail] 만 두고 접는다.
const _foldOver = 24;
const _head = 10;
const _tail = 6;

/// 도는 명령은 끝이 중요하다 — 뒤 이만큼만.
const _live = 16;

const _mono = TextStyle(
  fontFamily: 'TermMono',
  fontFamilyFallback: Look.flowMonoFallback,
  fontSize: Look.sub,
  height: 1.35,
);

class _ShellBlocksViewState extends State<ShellBlocksView> {
  static const _waitMs = 15000;
  static const _pollEvery = Duration(seconds: 2);

  final _feed = ShellFeed();
  final _open = <int>{};
  final _fetching = <int>{};
  final _scroll = ScrollController();
  final _taps = <String, TapGestureRecognizer>{};
  Timer? _timer;
  bool _polling = false;
  bool _old = false;
  bool _away = false;
  String? _error;

  /// 셸이 선 폴더 — 열린 파일 트리 시트가 이걸 따라 새 폴더를 편다.
  late final _cwd = ValueNotifier<String?>(widget.pane.cwd.isEmpty ? null : widget.pane.cwd);

  /// 이름 후보용 폴더 목록 — 묵은 지 [_listFresh] 가 넘으면 다시 받는다.
  static const _listFresh = Duration(seconds: 10);
  final _lists = <String, ({DateTime at, List<TreeEntry> entries})>{};
  final _listing = <String>{};
  Timer? _listWait;

  /// 원본의 기록에서 고른, 친 글에 이어질 명령.
  List<String> _past = const [];
  Timer? _askWait;
  bool _askOff = false;
  String? _home;
  bool _homeAsked = false;

  @override
  void initState() {
    super.initState();
    BackgroundGrace.instance.addListener(_graceChanged);
    _scroll.addListener(_onScroll);
    widget.input?.addListener(_onInput);
    if (widget.active) _start();
  }

  @override
  void didUpdateWidget(ShellBlocksView old) {
    super.didUpdateWidget(old);
    if (old.active != widget.active) _graceChanged();
    if (old.bottomTick != widget.bottomTick) _toBottom();
    if (old.input != widget.input) {
      old.input?.removeListener(_onInput);
      widget.input?.addListener(_onInput);
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    _askWait?.cancel();
    _listWait?.cancel();
    widget.input?.removeListener(_onInput);
    _cwd.dispose();
    BackgroundGrace.instance.removeListener(_graceChanged);
    _scroll.dispose();
    for (final t in _taps.values) {
      t.dispose();
    }
    super.dispose();
  }

  void _graceChanged() {
    if (BackgroundGrace.instance.live && widget.active && !_old) {
      _start();
    } else {
      _timer?.cancel();
      _timer = null;
    }
  }

  void _start() {
    _poll();
    _timer ??= Timer.periodic(_pollEvery, (_) => _poll());
  }

  /// 목록은 거꾸로 쌓여 0 이 맨 아래다.
  void _onScroll() {
    final away = _scroll.hasClients && _scroll.offset > 240;
    if (away != _away) setState(() => _away = away);
  }

  void _toBottom() {
    if (_scroll.hasClients) _scroll.jumpTo(0);
  }

  Future<void> _poll() async {
    if (_polling || !mounted || _old) return;
    _polling = true;
    var again = false;
    try {
      final before = _feed.since;
      final answer = await widget.server.shellBlocks(
        widget.pane.id,
        machine: widget.pane.machine,
        since: _feed.since,
        have: _feed.have,
        waitMs: _feed.loaded ? _waitMs : null,
      );
      if (!mounted) return;
      if (answer == null) {
        if (!_feed.loaded) setState(() => _error = '$_where을 못 찾았어요');
        return;
      }
      setState(() {
        _feed.merge(answer);
        _error = null;
      });
      _cwd.value = _shellCwd;
      // 기다려 받은 바뀜이면 곧바로 다음 바뀜을 기다린다 — 타이머 박자를 안 기다린다.
      again = before != null && before != _feed.since && widget.active;
    } on ServerException catch (e) {
      if (!mounted) return;
      if (e.status == 404) {
        setState(() => _old = true);
        _timer?.cancel();
      } else if (!_feed.loaded) {
        setState(() => _error = e.message);
      }
    } finally {
      _polling = false;
      if (again && mounted) {
        // 도는 빌드처럼 계속 바뀌면 답이 바로바로 온다 — 숨 돌릴 틈을 둔다.
        Timer(const Duration(milliseconds: 250), _poll);
      }
    }
  }

  Future<void> _toggle(ShellBlock b) async {
    setState(() => _open.contains(b.id) ? _open.remove(b.id) : _open.add(b.id));
    if (!_open.contains(b.id) || b.gap == 0 || b.running) return;
    if (!_fetching.add(b.id)) return;
    try {
      final answer = await widget.server.shellBlocks(
        widget.pane.id,
        machine: widget.pane.machine,
        block: b.id,
      );
      final whole = ShellBlock.parse((answer?['blocks'] as List?)?.firstOrNull);
      if (whole != null && mounted) setState(() => _feed.replace(whole));
    } on ServerException catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(e.message)));
      }
    } finally {
      _fetching.remove(b.id);
    }
  }

  /// 명령이 도는 곳 — 데스크톱 칸이거나, 창 밖 셸 그 자체.
  String get _where => widget.pane.isWebShell ? '이 셸' : '데스크톱 칸';

  /// 폴더 고리 하나의 누름 — 같은 폴더는 같은 인식기를 다시 쓴다.
  GestureRecognizer _tapFor(String path) =>
      _taps[path] ??= TapGestureRecognizer()..onTap = () => _goTo(path);

  void _goTo(String path) => _run('cd -- ${shellQuote(path)}');

  /// 명령을 바로 친다. 도는 명령이 있으면 그 프로그램의 입력이 되니 안 보낸다.
  void _run(String command) {
    final send = widget.onCommand;
    if (send == null) return;
    if (_feed.running) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(content: Text('명령이 도는 중이라 지금은 못 쳐요 — 끝나면 눌러 주세요')),
      );
      return;
    }
    send(command);
  }

  String? get _shellCwd => _feed.cwd ?? (widget.pane.cwd.isEmpty ? null : widget.pane.cwd);

  CompletionTarget? _targetFor(String text) {
    final cwd = _shellCwd;
    return cwd == null ? null : completionTarget(text, cwd: cwd, home: _home);
  }

  /// 친 글이 바뀔 때 — 끝 낱말 자리의 폴더 목록이 없거나 묵었으면 잠깐 쉬었다 받는다(글자마다 묻지 않게).
  void _onInput() {
    final text = widget.input?.text ?? '';
    _askWait?.cancel();
    if (!_askOff && text.trim().isNotEmpty) {
      _askWait = Timer(const Duration(milliseconds: 120), () => unawaited(_askHistory(text)));
    }
    if (!_homeAsked && text.startsWith('~/', lastWordStart(text))) {
      _homeAsked = true;
      unawaited(_askHome());
    }
    final target = _targetFor(text);
    if (target == null || _listing.contains(target.dir)) return;
    final have = _lists[target.dir];
    if (have != null && DateTime.now().difference(have.at) < _listFresh) return;
    _listWait?.cancel();
    _listWait = Timer(const Duration(milliseconds: 120), () => unawaited(_listDir(target.dir)));
  }

  /// 원본의 기록 전체에서 이어질 명령 — 이 칸에서 친 것만 아는 묶음보다 넓다.
  Future<void> _askHistory(String text) async {
    try {
      final found = await widget.server.shellSuggest(widget.pane.id, text, machine: widget.pane.machine);
      if (mounted && widget.input?.text == text) setState(() => _past = found);
    } on ServerException catch (e) {
      // 모르는 옛 데스크톱이면 그만 묻고, 이 칸에서 친 명령만으로 잇는다.
      _askOff = e.status == 404;
    }
  }

  Future<void> _askHome() async {
    try {
      _home = await widget.server.homeDir(machine: widget.pane.machine);
      if (mounted) _onInput();
    } on ServerException {
      // 홈을 모르면 `~/` 뒤 이름만 못 채운다.
    }
  }

  Future<void> _listDir(String dir) async {
    if (!_listing.add(dir)) return;
    List<TreeEntry> entries = const [];
    try {
      entries = await widget.server.shellTree(dir, machine: widget.pane.machine, git: false);
    } on ServerException {
      // 아직 없는 폴더·끊김 — 지난 명령 후보만. 빈 목록도 적어 둬 글자마다 다시 묻지 않는다.
    } finally {
      _listing.remove(dir);
    }
    if (!mounted) return;
    if (_lists.length >= 32) _lists.remove(_lists.keys.first);
    setState(() => _lists[dir] = (at: DateTime.now(), entries: entries));
  }

  List<ShellCompletion> _completions(String text) {
    final target = _targetFor(text);
    return shellCompletions(
      text,
      history: [..._past, for (final b in _feed.blocks.reversed) b.cmd.trim()],
      target: target,
      entries: target == null ? const [] : _lists[target.dir]?.entries ?? const [],
    );
  }

  /// 칩 줄 — 입력칸이 비면 추천(누르면 채움, 길게 누르면 바로 침), 치는 중이면 이어질 후보(누르면 그 글로 채움).
  Widget _chipRow(TerminalPalette palette, ValueChanged<String> draft, String text) {
    final items = text.trim().isEmpty
        ? [for (final c in _suggestions()) (label: c, fill: c, run: true)]
        : [for (final c in _completions(text)) (label: c.label, fill: c.text, run: c.history)];
    return SizedBox(
      height: Look.tap,
      child: ListView(
        scrollDirection: Axis.horizontal,
        padding: const EdgeInsets.symmetric(horizontal: Look.pagePad),
        children: [
          for (final c in items)
            Padding(
              padding: const EdgeInsets.only(right: 8),
              child: Center(
                child: _Chip(
                  label: c.label,
                  palette: palette,
                  onTap: () => draft(c.fill),
                  onLongPress: c.run ? () => _run(c.fill) : null,
                ),
              ),
            ),
        ],
      ),
    );
  }

  /// 입력칸 위 추천 — 늘 쓰는 것 몇 개와 최근에 친 명령 셋(겹치면 한 번). 빈 셸은 시작 칩(PC 와 같다).
  List<String> _suggestions() {
    if (_feed.fresh) return ['ls', if (_feed.branch != null) 'git status', 'claude'];
    final fixed = ['cd ..', 'ls', if (_feed.branch != null) ...['git status', 'git pull']];
    final recent = <String>[];
    for (final b in _feed.blocks.reversed) {
      final cmd = b.cmd.trim();
      if (cmd.isEmpty || fixed.contains(cmd) || recent.contains(cmd)) continue;
      recent.add(cmd);
      if (recent.length == 3) break;
    }
    return [...recent, ...fixed];
  }

  void _copy(ShellBlock b) {
    Clipboard.setData(ClipboardData(text: '\$ ${b.cmd}\n${b.plain}'));
    ScaffoldMessenger.of(context).showSnackBar(
      const SnackBar(content: Text('명령과 결과를 복사했어요')),
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([widget.session, phoneThemeMode]),
    builder: (context, _) {
      final s = widget.session;
      final palette = TerminalPalette.forViewer(
        context,
        mode: phoneThemeMode.value,
        source: s.tokens,
      );
      final action = TextButton(
        onPressed: widget.onTerminal,
        child: const Text('터미널로 보기'),
      );
      if (_old) {
        return _Centered(
          (_) => TwinsNotice(
            text: '이 데스크톱 버전은 명령 묶음을 몰라요\n새 버전에서 보여요',
            action: action,
          ),
        );
      }
      if (!_feed.loaded) {
        return _Centered(
          (_) => _error == null
              ? const TwinsLoading(label: '명령을 받는 중', size: Look.twinsSmall)
              : TwinsNotice(
                  text: _error!,
                  color: Theme.of(context).colorScheme.error,
                  action: action,
                ),
        );
      }
      if (!_feed.integration || _feed.alt || s.grid.alt) {
        return _shrunkGrid(context, s, palette);
      }
      // 셸이 폴더를 아직 안 알렸으면(막 연 셸) 칸의 폴더 — 비워 두면 어디인지 안 보였다.
      final cwd = _shellCwd;
      final branch = _feed.branch;
      final place = cwd == null
          ? null
          : PlaceLine(
              cwd: cwd,
              branch: branch,
              style: _mono.copyWith(color: mixToward(palette.fg, palette.bg, 0.4)),
              onTap: () => showShellTree(
                context,
                server: widget.server,
                machine: widget.pane.machine,
                root: _cwd,
                palette: palette,
                onCd: widget.onCommand == null ? null : _goTo,
              ),
            );
      final draft = widget.onDraft;
      final input = widget.input;
      // 칩은 자판으로 치기 번거로운 폰 몫 — 고쳐서 보내도록 채우기만 한다.
      final chips = draft == null
          ? null
          : input == null
          ? _chipRow(palette, draft, '')
          : ListenableBuilder(
              listenable: input,
              builder: (context, _) => _chipRow(palette, draft, input.text),
            );
      return ColoredBox(
        color: palette.bg,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Expanded(child: DismissKeyboard(child: _list(palette))),
            ?place,
            ?chips,
          ],
        ),
      );
    },
  );

  Widget _list(TerminalPalette palette) => Stack(
          children: [
            if (_feed.fresh)
              _Centered(
                (roomy) => roomy
                    ? const TwinsNotice(text: _freshText)
                    : Padding(
                        padding: const EdgeInsets.all(Look.fieldGap),
                        child: Text(
                          _freshText,
                          textAlign: TextAlign.center,
                          style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                            color: Theme.of(context).colorScheme.onSurfaceVariant,
                          ),
                        ),
                      ),
              )
            else
              ListView.builder(
                controller: _scroll,
                reverse: true,
                keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
                padding: const EdgeInsets.fromLTRB(12, 8, 12, 8),
                itemCount: _feed.blocks.length,
                itemBuilder: (context, i) => _Card(
                  block: _feed.blocks[_feed.blocks.length - 1 - i],
                  palette: palette,
                  open: _open.contains(_feed.blocks[_feed.blocks.length - 1 - i].id),
                  onToggle: _toggle,
                  onCopy: _copy,
                  onRun: widget.onCommand == null ? null : _run,
                  onDraft: widget.onDraft,
                  tapFor: widget.onCommand == null ? null : _tapFor,
                ),
              ),
            if (_away)
              Positioned(
                right: 12,
                bottom: 12,
                child: IconButton.filledTonal(
                  tooltip: '맨 아래로',
                  onPressed: _toBottom,
                  icon: Icon(Glyphs.keyboard_arrow_down),
                ),
              ),
          ],
        );

  /// 셸 통합 없음·전체 화면 프로그램 — 원본 격자를 폭에 맞춰 줄여 보기만 한다.
  Widget _shrunkGrid(BuildContext context, TermSession s, TerminalPalette palette) {
    final theme = Theme.of(context);
    final why = _feed.integration
        ? '전체 화면 프로그램이 도는 중이에요 · $_where을 줄여 보여요(두 손가락으로 키워 봐요)'
        : '이 칸은 셸 통합이 없어 명령을 못 나눠요 · $_where을 줄여 보여요(두 손가락으로 키워 봐요)';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(Look.pagePad, 6, Look.pagePad, 6),
          child: Text(
            why,
            style: theme.textTheme.bodySmall?.copyWith(
              fontSize: Look.sub,
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
        ),
        Expanded(
          child: LayoutBuilder(
            builder: (context, constraints) {
              // 전체 화면 프로그램이 도는 동안 터미널 화면이 이 크기를 쥔다(TermSession.holdViewport) — 폰 폭으로 그리게.
              if (constraints.hasBoundedHeight) {
                final (cols, rows) = phoneViewport(constraints.maxWidth, constraints.maxHeight);
                WidgetsBinding.instance.addPostFrameCallback((_) {
                  if (mounted) s.setViewport(cols, rows);
                });
              }
              return GridCanvas(
                onOpenLink: (href) => showResultLink(context, widget.server, href, cwd: widget.pane.cwd, machine: widget.pane.machine),
                grid: s.grid,
                images: s.images,
                version: s.grid.version,
                palette: palette,
                contain: true,
              );
            },
          ),
        ),
      ],
    );
  }
}

/// 명령 칩 — 고정폭 글자의 알약. 긴 명령은 줄인다.
const _freshText = '아직 친 명령이 없어요\n아래 입력칸에 치거나 칩을 골라 채워요\n폴더 줄을 누르면 파일 트리가 열려요';

/// 안내를 칸 가운데에. 눕힌 폰은 칸이 낮아(자판까지 뜨면 50 남짓) 그림과 세 줄이 넘쳐 잘렸다(2026-12-17) —
/// 칸보다 크면 굴리고, [Look.noticeArtMinH] 보다 낮으면 [builder] 가 그림을 뺄 수 있게 알려 준다.
class _Centered extends StatelessWidget {
  const _Centered(this.builder);

  final Widget Function(bool roomy) builder;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) => SingleChildScrollView(
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: box.maxHeight),
        child: Center(child: builder(box.maxHeight >= Look.noticeArtMinH)),
      ),
    ),
  );
}

class _Chip extends StatelessWidget {
  const _Chip({required this.label, required this.palette, required this.onTap, this.onLongPress});

  final String label;
  final TerminalPalette palette;
  final VoidCallback onTap;
  final VoidCallback? onLongPress;

  @override
  Widget build(BuildContext context) {
    final edge = mixToward(palette.fg, palette.bg, 0.7);
    return Material(
      color: mixToward(palette.bg, palette.fg, 0.06),
      shape: StadiumBorder(side: BorderSide(color: edge)),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        onLongPress: onLongPress,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 32, maxWidth: 200),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Align(
              widthFactor: 1,
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: _mono.copyWith(color: palette.fg),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _Card extends StatelessWidget {
  const _Card({
    required this.block,
    required this.palette,
    required this.open,
    required this.onToggle,
    required this.onCopy,
    this.onRun,
    this.onDraft,
    this.tapFor,
  });

  final ShellBlock block;
  final TerminalPalette palette;
  final bool open;
  final ValueChanged<ShellBlock> onToggle;
  final ValueChanged<ShellBlock> onCopy;

  /// 이 명령을 다시 친다.
  final ValueChanged<String>? onRun;

  /// 명령 줄을 누르면 입력칸으로 — 고쳐서 다시 친다.
  final ValueChanged<String>? onDraft;

  /// 폴더 고리의 누름 인식기. 없으면 고리를 그리지 않는다.
  final GestureRecognizer Function(String path)? tapFor;

  @override
  Widget build(BuildContext context) {
    final b = block;
    final fill = mixToward(palette.bg, palette.fg, 0.06);
    final dim = mixToward(palette.fg, palette.bg, 0.4);
    final (dot, meta) = _status(b, palette, dim, Theme.of(context).colorScheme.error);
    final lines = b.lines;
    final all = [for (var i = 0; i < lines.length; i++) i];
    // 접기: (보일 줄 번호, 접기 줄을 끼울 자리, 접기 줄 글). 번호는 고리가 가리키는 줄과 같다.
    final (List<int> shown, int? foldAt, String foldText) =
        b.running && !open && lines.length > _live
        ? (
            all.sublist(lines.length - _live),
            0,
            '앞 ${lines.length - _live + b.gap}줄',
          )
        : !b.running && !open && lines.length > _foldOver
        ? (
            [...all.take(_head), ...all.skip(lines.length - _tail)],
            _head,
            '가운데 ${lines.length - _head - _tail + b.gap}줄 더 보기',
          )
        : open && b.gap > 0
        ? (all, b.gapAt ?? lines.length, '${b.gap}줄 받는 중…')
        : open && lines.length > _foldOver
        ? (all, lines.length, '접기')
        : (all, null, '');
    final note = b.tui
        ? '전체 화면 프로그램이었어요 — 그 화면은 데스크톱 칸에만 있어요'
        : b.dropped > 0
        ? '너무 길어 앞 ${b.dropped}줄은 데스크톱도 버렸어요'
        : null;
    Widget out(List<int> part) => SelectableText.rich(
      TextSpan(
        style: _mono.copyWith(color: palette.fg),
        children: [
          for (var i = 0; i < part.length; i++) ...[
            if (i > 0) const TextSpan(text: '\n'),
            ..._lineSpans(part[i], fill),
          ],
        ],
      ),
    );
    Widget fold() => InkWell(
      onTap: () => onToggle(b),
      borderRadius: BorderRadius.circular(Look.radiusSm),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Look.tap),
        child: Row(
          children: [
            Icon(
              foldText == '접기' ? Glyphs.expand_less : Glyphs.expand_more,
              size: 18,
              color: dim,
            ),
            const SizedBox(width: 6),
            Text(foldText, style: TextStyle(fontSize: Look.sub, color: dim)),
          ],
        ),
      ),
    );
    final at = foldAt;
    return Padding(
      padding: const EdgeInsets.only(top: 8),
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: Look.corners,
          color: fill,
          border: b.running ? Border.all(color: palette.cursor) : null,
        ),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(12, 4, 4, 10),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              InkWell(
                onTap: b.cmd.isEmpty || onDraft == null ? null : () => onDraft!(b.cmd),
                onLongPress: () => onCopy(b),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minHeight: Look.tap),
                  child: Row(
                    children: [
                      Container(
                        width: 8,
                        height: 8,
                        decoration: BoxDecoration(
                          color: dot,
                          shape: BoxShape.circle,
                        ),
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          b.cmd.isEmpty ? '(명령 줄을 못 읽었어요)' : b.cmd,
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                          style: _mono.copyWith(
                            color: b.cmd.isEmpty ? dim : palette.fg,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                      ),
                      const SizedBox(width: 8),
                      Text(meta, style: TextStyle(fontSize: Look.sub, color: dim)),
                      if (onRun != null && b.cmd.isNotEmpty && !b.running)
                        IconButton(
                          tooltip: '다시 실행',
                          onPressed: () => onRun!(b.cmd),
                          iconSize: 18,
                          color: dim,
                          icon: Icon(Glyphs.replay),
                        ),
                      IconButton(
                        tooltip: '명령과 결과 복사',
                        onPressed: () => onCopy(b),
                        iconSize: 18,
                        color: dim,
                        icon: Icon(Glyphs.content_copy_outlined),
                      ),
                    ],
                  ),
                ),
              ),
              Padding(
                padding: const EdgeInsets.only(right: 8),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (note != null)
                      Text(note, style: TextStyle(fontSize: Look.sub, color: dim)),
                    if (at == null)
                      if (shown.isNotEmpty) out(shown) else const SizedBox.shrink()
                    else ...[
                      if (at > 0) out(shown.sublist(0, at)),
                      fold(),
                      if (at < shown.length) out(shown.sublist(at)),
                    ],
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  (Color, String) _status(ShellBlock b, TerminalPalette palette, Color dim, Color danger) {
    if (b.running) {
      final ran = DateTime.now().millisecondsSinceEpoch - b.startMs;
      final took = tookLabel(ran < 0 ? 0 : ran);
      return (palette.cursor, took.isEmpty ? '도는 중' : '도는 중 · $took');
    }
    final took = b.ms == null ? '' : tookLabel(b.ms!);
    String withTook(String head) => [head, took].where((t) => t.isNotEmpty).join(' · ');
    return switch (b.exit) {
      0 => (StatusStyle.success, took),
      final int code => (danger, withTook('종료 $code')),
      null => (dim, withTook('멈춤')),
    };
  }

  /// 한 줄을 조각으로 — 폴더 고리 자리는 조각을 갈라 강조색·밑줄과 누름을 단다.
  List<TextSpan> _lineSpans(int index, Color fill) {
    final runs = block.lines[index];
    final tap = tapFor;
    final links = block.links.where((l) => l.line == index).toList();
    if (tap == null || links.isEmpty) return [for (final r in runs) _span(r, fill)];
    final out = <TextSpan>[];
    var at = 0;
    for (final r in runs) {
      final chars = r.text.runes.toList();
      var from = 0;
      while (from < chars.length) {
        final pos = at + from;
        final link = links.where((l) => pos >= l.start && pos < l.start + l.length).firstOrNull;
        final end = link != null
            ? (link.start + link.length - at).clamp(from + 1, chars.length)
            : (links
                      .map((l) => l.start - at)
                      .where((s) => s > from)
                      .fold(chars.length, (m, s) => s < m ? s : m))
                  .clamp(from + 1, chars.length);
        final piece = Run(String.fromCharCodes(chars.sublist(from, end)), r.fg, r.bg, r.flags);
        final span = _span(piece, fill);
        out.add(
          link == null
              ? span
              : TextSpan(
                  text: span.text,
                  style: span.style?.copyWith(
                    color: palette.cursor,
                    decoration: TextDecoration.underline,
                    decorationColor: palette.cursor,
                  ),
                  recognizer: tap(link.path),
                ),
        );
        from = end;
      }
      at += chars.length;
    }
    return out;
  }

  /// 격자와 같은 색 규칙(grid_canvas `_RowCache`) — 반전·흐림·스스로 고른 색의 대비 바닥.
  TextSpan _span(Run r, Color fill) {
    final inverse = r.flags & flagInverse != 0;
    var fg = palette.resolve(inverse ? r.bg : r.fg, foreground: !inverse);
    final ownBg = inverse || r.bg is! DefaultColor;
    final bg = ownBg ? palette.resolve(inverse ? r.fg : r.bg, foreground: inverse) : fill;
    if (r.flags & flagDim != 0) {
      fg = mixToward(fg, bg, 0.55);
    } else if (namesOwnColor(inverse ? r.bg : r.fg)) {
      fg = enforceContrast(fg, bg, palette.minContrast);
    }
    return TextSpan(
      text: r.text,
      style: TextStyle(
        color: fg,
        backgroundColor: ownBg ? bg : null,
        fontWeight: r.flags & flagBold != 0 ? FontWeight.w600 : null,
        fontStyle: r.flags & flagItalic != 0 ? FontStyle.italic : null,
        decoration: r.flags & flagUnderline != 0 ? TextDecoration.underline : null,
      ),
    );
  }
}
