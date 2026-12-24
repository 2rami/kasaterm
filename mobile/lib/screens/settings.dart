import 'dart:async';

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';

import '../app_release.dart';
import '../character_picks.dart';
import '../key_bar_prefs.dart';
import '../push.dart';
import '../look.dart';
import '../relay_account.dart';
import '../server.dart';
import '../status_style.dart';
import '../theme_prefs.dart';
import '../twins_loading.dart';
import '../weather/model.dart';
import '../weather/store.dart';
import '../wide_layout.dart';
import 'account_profile.dart';
import 'character_picks.dart';
import 'claude_accounts.dart';
import 'controls.dart';
import 'delete_account.dart';
import 'desktop_controls.dart';
import 'desktop_tools.dart';
import 'settings_account.dart';
import 'settings_general.dart';
import 'settings_hub.dart';
import 'settings_devices.dart';
import 'settings_glyph.dart';
import 'settings_look.dart';
import 'settings_notifications.dart';
import 'settings_terminal.dart';
import '../apple_look.dart';
import '../glyphs.dart';
import '../hub_model.dart';

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({
    super.key,
    required this.server,
    required this.onChangeAddress,
    this.installId,
    this.accountApi,
    this.onAccountDeleted,
    this.requestDeletion,
    this.devices,
    this.hub,
    this.onDocs,
    this.start = SettingsPage.general,
    this.onClose,
  });

  final Server server;
  final Future<void> Function() onChangeAddress;

  /// 「연결 기기」 줄의 대수 — 허브 목록이 이미 안다.
  final int? devices;

  /// 방 화면의 보기 설정과 문서로 가는 길. 허브에서 연 설정에만 있다.
  final HubModel? hub;
  final VoidCallback? onDocs;

  /// 두 칸일 때 처음 오른쪽에 펼 페이지.
  final SettingsPage start;

  /// 떠 있는 설정창(`settings_window.dart`)이면 닫는 길 — 뒤에 진짜 화면이 보이니 외형의 미리보기를 걷는다.
  final VoidCallback? onClose;

  /// 검사용 — 이 설치의 고정 id 를 키체인 대신 준다.
  final Future<String> Function()? installId;

  /// 검사용 — 계정 길(`/relay/…`)을 가짜 관문으로. 없으면 [server] 의 계정 세션으로 붙는다.
  final RelayAccountApi Function()? accountApi;
  final Future<void> Function(AccountDeletionStatus)? onAccountDeleted;
  final SubmitAccountDeletion? requestDeletion;

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

/// 첫 화면의 페이지 줄 — 데스크톱 설정 옆 목록의 같은 이름 페이지. 데스크톱의 「창과 칸」·「피드백」은 폰에 짝이 없다.
enum SettingsPage { general, devices, hub, look, terminal, agents, characters, account, notifications }

/// 첫 화면 줄 하나 — 이름과 지금 값([value]) 한 줄. [words] 는 찾기에 걸리는 그 페이지 안의 설정 이름.
class _Entry {
  const _Entry(
    this.page,
    this.key,
    this.title, {
    required this.icon,
    this.mark,
    this.value,
    this.words = const [],
    this.trailing,
    this.run,
  });

  /// 없으면 페이지 대신 [run] 을 하는 줄 — 「작업 중 표시」·「문서」.
  final SettingsPage? page;
  final VoidCallback? run;
  final String key;
  final String title;
  final IconData icon;

  /// 안드로이드의 그림. 없으면 [icon].
  final SettingsGlyph? mark;
  final String? value;
  final List<String> words;
  final Widget? trailing;

  bool hits(String query) => '$title ${value ?? ''} ${words.join(' ')}'.toLowerCase().contains(query);
}

/// 설정 첫 화면 — 데스크톱 설정 옆 목록과 같은 차례·묶음·이름(design.md 「설정 창」). 머리줄의 찾기 단추가 여는 칸은 페이지 이름과
/// 그 안의 설정 이름을 함께 찾는다. 새 버전이 있으면 계정 판 아래에 버전 카드가 선다.
/// 폰은 줄을 눌러 그 페이지로 들어가고, 넓으면(아이패드의 떠 있는 설정창·눕힌 폰, `settingsSplit`) 데스크톱처럼 왼쪽 목록 +
/// 오른쪽 페이지 두 칸이다.
class _SettingsScreenState extends State<SettingsScreen> {
  Server get server => widget.server;

  /// 마지막으로 그린 판이 두 칸인지 — 줄을 눌렀을 때 들어갈지 오른쪽 칸을 바꿀지 가른다.
  bool _split = false;

  /// 두 칸일 때 오른쪽에 연 페이지. 처음은 목록 맨 위(데스크톱 설정과 같다).
  late SettingsPage _selected = widget.start;

  final _query = TextEditingController();
  bool _searching = false;

  /// 마지막으로 그린 첫 화면 줄 — 찾기 Enter 가 쓴다.
  List<List<_Entry>> _shown = const [];

  /// 「알림」 줄의 요약 — 그 페이지에서 iOS 설정에 다녀오면 다시 읽는다.
  late Future<PushPermission?> _push = PushBridge.permission();

  late final Future<AppRelease?> _release = server.latestRelease();
  late final Future<OAuthProviders> _providers = _loadProviders();

  /// 새 버전 설치 기록 — 「앱 일반」이 받는다. 못 받으면 빈 기록(설정을 막을 일이 아니다).
  late final Future<List<String>> _trail = releaseTrail().catchError((Object _) => const <String>[]);

  /// 이 계정의 얼굴과 로그인 방법. 계정으로 붙지 않았거나 못 받았으면 null.
  AccountProfile? _profile;

  /// 「코딩 에이전트」·「캐릭터」 줄의 값. 못 받으면 값 없이 이름만 선다.
  int? _agents;
  String? _theme;

  /// 계정 길 — 계정으로 붙었을 때만. 옛 주소 연결은 null.
  RelayAccountApi Function()? get _api {
    if (widget.accountApi case final api?) return api;
    final session = server.account;
    return session == null ? null : () => RelayAccountApi(session.origin, session: session);
  }

  @override
  void initState() {
    super.initState();
    unawaited(_loadProfile());
    unawaited(_loadAgents());
    unawaited(_loadTheme());
    unawaited(keyBarLayout.ensureLoaded());
  }

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  Future<void> _loadProfile() async {
    final api = _api?.call();
    if (api == null) return;
    try {
      final profile = await api.profile();
      if (mounted) {
        setState(() => _profile = profile);
      }
    } on AccountException {
      // 계정 페이지가 까닭을 보인다.
    } finally {
      api.close();
    }
  }

  Future<void> _loadAgents() async {
    try {
      final got = await server.claudeDeviceAccounts();
      if (mounted) setState(() => _agents = got.accounts.length + got.codexAccounts.length);
    } on ServerException {
      // 값은 장식이다 — 페이지가 까닭을 보인다.
    }
  }

  Future<void> _loadTheme() async {
    final api = _api?.call();
    if (api == null) return;
    try {
      final (choices, synced) = await (server.characterChoices(), api.readSyncWith(const ['character_theme'])).wait;
      final id = synced.settings['character_theme'];
      final key = themeKeyOf(id is String ? id : '');
      final label = ThemeCard.listFrom(choices).where((t) => t.key == key).firstOrNull?.label;
      if (mounted) setState(() => _theme = label);
    } on ParallelWaitError {
      // 값은 장식이다 — 페이지가 까닭을 보인다.
    } finally {
      api.close();
    }
  }

  Future<OAuthProviders> _loadProviders() async {
    final api = _api?.call();
    if (api == null) return const OAuthProviders([]);
    try {
      return await api.oauthProviders();
    } finally {
      api.close();
    }
  }

  Future<void> _editProfile() async {
    final api = _api;
    final profile = _profile;
    if (api == null || profile == null) return;
    final next = await showProfileSheet(context, profile: profile, api: api);
    if (next != null && mounted) setState(() => _profile = next);
    // 사진은 시트 안에서 바로 바뀌니 닫기만 해도 다시 받는다.
    await _loadProfile();
  }

  Widget _pageOf(BuildContext context, SettingsPage page) => Theme(
    data: settingsControlsTheme(Theme.of(context)),
    child: switch (page) {
      SettingsPage.look => LookSettingsScreen(server: server, preview: widget.onClose == null),
      SettingsPage.terminal => const TerminalSettingsScreen(),
      SettingsPage.account => AccountSettingsScreen(
        api: _api!,
        providers: _providers,
        profile: _profile,
        installId: widget.installId,
        onDeleted: widget.onAccountDeleted,
        requestDeletion: widget.requestDeletion,
        onProfile: (p) {
          if (mounted) setState(() => _profile = p);
        },
      ),
      SettingsPage.agents => ClaudeAccountsScreen(server: server),
      SettingsPage.characters => CharacterPicksScreen(server: server, api: _api!),
      SettingsPage.devices => DeviceSettingsScreen(server: server, api: _api),
      SettingsPage.general => GeneralSettingsScreen(server: server, release: _release, trail: _trail),
      SettingsPage.notifications => const NotificationSettingsScreen(),
      SettingsPage.hub => HubSettingsScreen(model: widget.hub!),
    },
  );

  Future<void> _go(_Entry entry) async {
    final page = entry.page;
    if (page == null) return entry.run!();
    if (_split) {
      setState(() => _selected = page);
    } else {
      await Navigator.of(context).push(MaterialPageRoute<void>(builder: (context) => _pageOf(context, page)));
      // 안에서 바꾼 것이 줄의 값에 바로 보이게.
      if (!mounted) return;
      if (page == SettingsPage.agents) unawaited(_loadAgents());
      if (page == SettingsPage.characters) unawaited(_loadTheme());
    }
    if (page == SettingsPage.notifications && mounted) setState(() => _push = PushBridge.permission());
  }

  Future<void> _pickWorkMark() async {
    final mark = await desktopChoice(
      context,
      '작업 중 표시',
      [for (final mark in WorkMark.values) (mark, mark.label)],
      selected: weather.settings.value.workMark,
    );
    if (mark != null) weather.set(weather.settings.value.withWorkMark(mark));
  }

  /// 페이지로 가는 줄 — 두 칸이면 › 대신 연 페이지를 강조 물로.
  Widget _row(_Entry e, int tone) {
    final mark = isApple(context) ? null : e.mark;
    return SettingsRow(
      key: Key(e.key),
      tone: tone,
      mark: mark,
      icon: mark == null ? e.icon : null,
      title: e.title,
      value: e.trailing == null ? e.value : null,
      trailing: e.trailing,
      chevron: !_split,
      selected: _split && _selected == e.page,
      flat: true,
      onTap: () => unawaited(_go(e)),
    );
  }

  Future<void> _forget(BuildContext context) async {
    final ok = await showAppAlert<bool>(
      context,
      builder: (context) => ModalLook(
        child: AlertDialog(
          title: Text(server.account == null ? '폰 주소 지우기' : '로그아웃'),
          content: Text(server.account == null ? '이 폰에 저장한 주소를 지웁니다.' : '이 폰의 로그인과 연결을 종료합니다. 다른 기기의 로그인은 유지됩니다.'),
          actions: [
            TextButton(onPressed: () => Navigator.pop(context, false), child: const Text('취소')),
            FilledButton(
              onPressed: () => Navigator.pop(context, true),
              child: Text(server.account == null ? '지우기' : '로그아웃'),
            ),
          ],
        ),
      ),
    );
    if (ok != true || !context.mounted) return;
    Navigator.of(context).popUntil((r) => r.isFirst);
    await widget.onChangeAddress();
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      _split = settingsSplit(box.maxWidth);
      if (!_split) return _list();
      final bg = Theme.of(context).scaffoldBackgroundColor;
      // 눕힌 폰의 노치는 옆 가장자리에 온다 — 칸 안 목록은 고정 여백이라 칸째 비켜 둔다.
      return PlainBackdrop(
        child: Row(
          children: [
            SafeArea(
              top: false,
              bottom: false,
              right: false,
              child: SizedBox(width: settingsNavWidth, child: _list()),
            ),
            const VerticalDivider(width: 1, thickness: 1),
            Expanded(child: SafeArea(top: false, left: false, child: _pagePane(bg))),
          ],
        ),
      );
    },
  );

  /// 두 칸의 오른쪽 — 페이지마다 제 길(Navigator)이라 그 안에서 여는 화면(일 권한·기기 이름 …)도 이 칸에 선다.
  /// 내용 열은 데스크톱처럼 상한 폭으로 가운데.
  /// 알림 띠도 이 칸 것만 이 칸에 — 두 Scaffold 가 한 ScaffoldMessenger 에 붙으면 같은 띠가 양쪽에 뜬다.
  Widget _pagePane(Color bg) => ScaffoldMessenger(
    child: ColoredBox(
      color: bg,
      child: Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: settingsPageMaxWidth + 2 * Look.pagePad),
          child: Navigator(
            key: ValueKey(_selected),
            onGenerateRoute: (_) => MaterialPageRoute<void>(builder: (context) => _pageOf(context, _selected)),
          ),
        ),
      ),
    ),
  );

  Widget _list() {
    return Theme(data: settingsControlsTheme(Theme.of(context)), child: _settingsList());
  }

  Widget _settingsList() {
    final account = server.account;
    final query = _query.text.trim().toLowerCase();
    return SettingsBackdrop(
      child: Scaffold(
        backgroundColor: Colors.transparent,
        appBar: tabAppBar(
          context,
          back: widget.onClose == null,
          title: const Text('설정'),
          actions: [
            BarButton(
              key: const Key('settings-find'),
              tooltip: _searching ? '찾기 닫기' : '설정 찾기',
              icon: Icon(_searching ? Glyphs.close : Glyphs.search),
              onPressed: () => setState(() {
                _searching = !_searching;
                _query.clear();
              }),
            ),
            if (widget.onClose case final close?)
              BarButton(key: const Key('settings-close'), tooltip: '설정 닫기', icon: Icon(Glyphs.close), onPressed: close),
          ],
        ),
        body: FutureBuilder<AppRelease?>(
          future: _release,
          builder: (context, release) => FutureBuilder<PushPermission?>(
            future: _push,
            builder: (context, push) => ListenableBuilder(
              listenable: Listenable.merge([phoneThemeMode, keyBarLayout, weather.settings, ?widget.hub]),
              builder: (context, _) {
                final groups = _shown = _groups(release, push);
                final hits = [
                  for (final g in groups)
                    for (final e in g)
                      if (e.hits(query)) e,
                ];
                return ListView(
                  padding: EdgeInsets.fromLTRB(
                    Look.pagePad,
                    0,
                    Look.pagePad,
                    Look.groupGap + MediaQuery.paddingOf(context).bottom,
                  ),
                  children: [
                    if (_searching) _searchField(),
                    if (query.isNotEmpty)
                      hits.isEmpty
                          ? Padding(
                              key: const Key('settings-no-results'),
                              padding: const EdgeInsets.only(top: Look.groupGap * 2),
                              child: Text(
                                '검색 결과 없음',
                                textAlign: TextAlign.center,
                                style: Theme.of(
                                  context,
                                ).textTheme.bodyMedium?.copyWith(color: Theme.of(context).colorScheme.onSurfaceVariant),
                              ),
                            )
                          : SettingsGroup(
                              flat: true,
                              key: const Key('settings-results'),
                              children: [for (final (i, e) in hits.indexed) _row(e, i)],
                            )
                    else ...[
                      Padding(
                        padding: const EdgeInsets.only(top: 4),
                        child: _AccountCard(
                          server: server,
                          profile: _profile,
                          api: _api,
                          onTap: _api != null && _profile != null ? () => unawaited(_editProfile()) : null,
                        ),
                      ),
                      if (release.data case final r? when r.newer)
                        ReleaseCard(key: const Key('release-banner'), release: _release, from: '설정 첫 화면'),
                      for (final (g, (key, entries)) in [
                        ('group-app', groups[0]),
                        ('group-look', groups[1]),
                        ('group-work', groups[2]),
                      ].indexed)
                        SettingsGroup(flat: true, key: Key(key), children: [for (final e in entries) _row(e, g)]),
                      SettingsGroup(
                        flat: true,
                        children: [
                          SettingsRow(
                            flat: true,
                            danger: true,
                            icon: Glyphs.logout_rounded,
                            title: account == null ? '주소 바꾸기 · 지우기' : '로그아웃',
                            onTap: () => _forget(context),
                          ),
                        ],
                      ),
                    ],
                  ],
                );
              },
            ),
          ),
        ),
      ),
    );
  }

  /// 찾기 칸 — Enter 는 첫 결과를 연다. 글을 바꾸자마자 Enter 가 오면 아직 다시 그리기 전이라 마지막 줄 목록에서 바로 찾는다.
  Widget _searchField() {
    void changed(String _) => setState(() {});
    void submit(String _) {
      final query = _query.text.trim().toLowerCase();
      if (query.isEmpty) return;
      final first = _shown.expand((g) => g).where((e) => e.hits(query)).firstOrNull;
      if (first != null) unawaited(_go(first));
    }

    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: isApple(context)
          ? CupertinoSearchTextField(
              key: const Key('settings-search'),
              controller: _query,
              autofocus: true,
              placeholder: '설정 찾기',
              onChanged: changed,
              onSubmitted: submit,
            )
          : TextField(
              key: const Key('settings-search'),
              controller: _query,
              autofocus: true,
              textInputAction: TextInputAction.search,
              decoration: InputDecoration(hintText: '설정 찾기', prefixIcon: Icon(Glyphs.search), isDense: true),
              onChanged: changed,
              onSubmitted: submit,
            ),
    );
  }

  /// 데스크톱 옆 목록의 세 묶음 — 앱 일반·연결 기기 / 외형·작업 중 표시 / 터미널·코딩 에이전트·캐릭터·계정·알림.
  List<List<_Entry>> _groups(AsyncSnapshot<AppRelease?> release, AsyncSnapshot<PushPermission?> push) {
    final api = _api;
    final fresh = release.data?.newer ?? false;
    final mode = phoneModes.firstWhere((m) => m.$1 == phoneThemeMode.value).$2;
    final apple = isApple(context);
    return [
      [
        _Entry(
          SettingsPage.general,
          'settings-general',
          '앱 일반',
          value: kasaBuild.isEmpty ? '개발 설치' : (release.data != null ? '최신' : null),
          icon: apple ? CupertinoIcons.gear : Glyphs.settings_outlined,
          words: const ['버전', '업데이트', '새 버전', '빌드', '앱 아이콘', '설치 기록'],
          trailing: fresh ? const _Pill('새 버전') : null,
        ),
        _Entry(
          SettingsPage.devices,
          'settings-devices',
          '연결 기기',
          value: (widget.devices ?? 0) == 0 ? null : '${widget.devices}대',
          icon: CupertinoIcons.device_laptop,
          mark: SettingsGlyph.devices,
          words: const ['기기 이름', 'PC 기능', '비밀 승인', 'Face ID', '브라우저', '개발 서버'],
        ),
        _Entry(
          null,
          'settings-pc',
          'PC 설정',
          run: () => unawaited(chooseDesktopSettings(context, server)),
          icon: apple ? CupertinoIcons.desktopcomputer : Glyphs.desktop_windows_outlined,
          words: const [
            '알림 소리', '음량', '배지', '투명도', '흐림', '움직임', '줄 높이', '합자', '커서', '복사', '스크롤', '하단 상태줄', '페르소나', //
            '로그인할 때 시작', '업데이트', '디스크', '덮개', '핫스팟', '잠자기', '모델', '추론', '권한', '셸', '파일', '테마', '배율',
          ],
        ),
      ],
      [
        _Entry(
          SettingsPage.look,
          'settings-look',
          '외형',
          value: mode,
          icon: CupertinoIcons.umbrella,
          mark: SettingsGlyph.appearance,
          words: const ['밝기', '다크', '어둡게', '밝게', '강조색', '모서리', '날씨', '비'],
        ),
        if (widget.hub case final hub?)
          _Entry(
            SettingsPage.hub,
            'settings-hub',
            '방 화면',
            value: '메뉴 ${hub.view.menu.shown.length}개',
            icon: apple ? CupertinoIcons.square_grid_2x2 : Glyphs.grid_view_outlined,
            words: const ['메뉴', '아이콘', '순서', '기기 고르기', '한 줄로 나열', '방 접기', '펼치기'],
          ),
        _Entry(
          null,
          'settings-work-mark',
          '작업 중 표시',
          run: () => unawaited(_pickWorkMark()),
          value: weather.settings.value.workMark?.label ?? (weather.settings.value.enabled ? '직접 맞춤' : '끔'),
          icon: CupertinoIcons.cloud_rain,
          mark: SettingsGlyph.weather,
          words: const ['비', '프로세스바', '날씨', '하는 중'],
        ),
      ],
      [
        _Entry(
          SettingsPage.terminal,
          'settings-terminal',
          '터미널',
          value: '키 ${keyBarLayout.value.shown.length}개',
          icon: apple ? CupertinoIcons.chevron_right_square : Glyphs.terminal_rounded,
          words: const ['키 줄', '키', 'esc', 'tab', 'ctrl', '글자', '글자 크기', '줄 간격', '행 간격', '폰트'],
        ),
        _Entry(
          SettingsPage.agents,
          'claude-accounts',
          '코딩 에이전트',
          value: _agents == null ? null : '$_agents계정',
          icon: CupertinoIcons.chevron_left_slash_chevron_right,
          mark: SettingsGlyph.agents,
          words: const ['Claude', '클로드', 'Codex', '코덱스', '로그인', '한도'],
        ),
        if (api != null)
          _Entry(
            SettingsPage.characters,
            'character-picks',
            '캐릭터',
            value: _theme,
            icon: CupertinoIcons.smiley,
            mark: SettingsGlyph.characters,
            words: const ['학생', '테마', '얼굴'],
          ),
        if (api != null)
          _Entry(
            SettingsPage.account,
            'settings-account',
            '계정',
            value: _ways(),
            icon: CupertinoIcons.person_crop_rectangle,
            mark: SettingsGlyph.account,
            words: const ['로그인', 'Google', '구글', 'GitHub', '깃허브', '아이디', '비밀번호', '일 권한', '프로필', '계정 지우기'],
          ),
        _Entry(
          SettingsPage.notifications,
          'settings-notifications',
          '알림',
          value: push.connectionState != ConnectionState.done
              ? null
              : switch (push.data?.state) {
                  PushState.on => '켬',
                  PushState.off => '끔',
                  PushState.unasked => '허용 전',
                  null => '받지 않음',
                },
          icon: apple ? CupertinoIcons.bell : Glyphs.notifications_outlined,
          words: const ['푸시', '소리', '배지', '알림 허용'],
        ),
        if (widget.onDocs case final docs?)
          _Entry(null, 'settings-docs', '문서', run: docs, icon: Glyphs.tab_docs, words: const ['파일', '볼트', '폴더', '마크다운']),
      ],
    ];
  }

  /// 이어진 로그인 방법 — 「Google·아이디」.
  String? _ways() {
    final profile = _profile;
    if (profile == null) return null;
    final ways = [
      for (final p in OAuthProvider.values)
        if (profile.linked(p) != null) p.label,
      if (profile.login != null) '아이디',
    ];
    return ways.isEmpty ? null : ways.join('·');
  }
}

/// 맨 위 계정 판 — 계정 사진(없으면 쌍둥이 그림) · 닉네임 · 데스크톱까지 가는 길. 누르면 프로필을 바꾼다.
class _AccountCard extends StatelessWidget {
  const _AccountCard({required this.server, this.profile, this.api, this.onTap});

  final Server server;
  final AccountProfile? profile;

  /// 계정 사진을 받는 길. 옛 주소 연결에서는 츠유와 아메를 표시한다.
  final RelayAccountApi Function()? api;
  final VoidCallback? onTap;

  /// 곧장 닿으면 초록, 관문을 거치면 주의색 점.
  ({String text, Color dot}) _path() {
    final way = server.relayedOf(null) ? '국내 중계' : '직통';
    return switch (server.pathOf(null)) {
      (true, final int ms) => (text: '$way ${ms}ms', dot: StatusStyle.success),
      (true, null) => (text: way, dot: StatusStyle.success),
      (false, _) => (text: '관문 경유 · 직통을 찾는 중', dot: StatusStyle.attention),
      null => (text: '관문 경유', dot: StatusStyle.attention),
    };
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tone = TwinTone.of(context);
    final dim = theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant);
    final characterArt = Container(
      width: Look.accountFace,
      height: Look.accountFace,
      decoration: BoxDecoration(
        borderRadius: Look.corners,
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [tone.skyWash, tone.amberWash],
        ),
      ),
      child: const Center(child: TwinsMark(face: 24)),
    );
    final api = this.api;
    Widget body() => Row(
      children: [
        if (api == null)
          characterArt
        else
          AccountFace(
            key: ValueKey(profile?.avatar?.key),
            avatar: profile?.avatar,
            api: api,
            size: Look.accountFace,
            fallback: characterArt,
          ),
        const SizedBox(width: Look.cardPad),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                profile?.name ?? server.account?.label ?? '연결된 주소',
                style: theme.textTheme.titleMedium?.copyWith(
                  fontSize: isApple(context) ? 20 : null,
                  fontWeight: FontWeight.w600,
                ),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
              const SizedBox(height: 3),
              Row(
                children: [
                  SizedBox.square(
                    dimension: 7,
                    child: DecoratedBox(decoration: BoxDecoration(color: _path().dot, shape: BoxShape.circle)),
                  ),
                  const SizedBox(width: 6),
                  Expanded(child: Text(_path().text, style: dim, maxLines: 1, overflow: TextOverflow.ellipsis)),
                ],
              ),
              // 계정 이름이 없는 주소 연결은 어디에 붙었는지가 이름 노릇을 한다.
              if (server.account == null) Text(server.describe(), style: dim, maxLines: 1, overflow: TextOverflow.ellipsis),
            ],
          ),
        ),
        if (onTap != null)
          Icon(Glyphs.chevron_right_rounded, size: 17, color: theme.colorScheme.onSurfaceVariant.withValues(alpha: 0.6)),
      ],
    );
    final changes = server.routeChanges;
    final card = Container(
      padding: const EdgeInsets.all(Look.settingPad),
      decoration: settingsCard(context),
      child: changes == null ? body() : ListenableBuilder(listenable: changes, builder: (context, _) => body()),
    );
    return onTap == null
        ? card
        : Semantics(
            button: true,
            label: '프로필 바꾸기',
            child: GestureDetector(key: const Key('account-card'), onTap: onTap, child: card),
          );
  }
}

/// 「새 버전」 같은 짧은 알림 알약 — 강조 물 위 강조 글자.
class _Pill extends StatelessWidget {
  const _Pill(this.text);

  final String text;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Container(
      height: Look.chipH,
      padding: const EdgeInsets.symmetric(horizontal: Look.chipPadX),
      alignment: Alignment.center,
      decoration: ShapeDecoration(shape: const StadiumBorder(), color: scheme.primary.withValues(alpha: 0.16)),
      child: Text(text, style: theme.textTheme.labelSmall?.copyWith(color: scheme.primary)),
    );
  }
}
