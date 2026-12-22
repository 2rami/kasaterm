import 'dart:async';

import 'package:flutter/cupertino.dart';
import 'package:flutter/material.dart';

import '../app_release.dart';
import '../key_bar_prefs.dart';
import '../push.dart';
import '../look.dart';
import '../relay_account.dart';
import '../server.dart';
import '../theme_prefs.dart';
import '../twins_loading.dart';
import '../wide_layout.dart';
import 'account_profile.dart';
import 'character_picks.dart';
import 'claude_accounts.dart';
import 'controls.dart';
import 'delete_account.dart';
import 'settings_account.dart';
import 'settings_general.dart';
import 'settings_devices.dart';
import 'settings_glyph.dart';
import 'settings_look.dart';
import 'settings_notifications.dart';
import 'settings_terminal.dart';
import '../apple_look.dart';
import '../glyphs.dart';

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({
    super.key,
    required this.server,
    required this.onChangeAddress,
    this.installId,
    this.accountApi,
    this.onAccountDeleted,
    this.requestDeletion,
  });

  final Server server;
  final Future<void> Function() onChangeAddress;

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
enum _Page { general, devices, look, terminal, agents, characters, account, notifications }

/// 첫 화면 줄 하나. 아이폰은 데스크톱 옆 목록과 같은 시스템 색 판에 SF 결 그림, 안드로이드는 쌍둥이 물빛 그림이다.
/// [words] 는 찾기에 걸리는 그 페이지 안의 설정 이름.
class _Entry {
  const _Entry(
    this.page,
    this.key,
    this.title,
    this.subtitle, {
    required this.apple,
    required this.tint,
    this.mark,
    this.icon,
    this.words = const [],
    this.trailing,
  });

  final _Page page;
  final String key;
  final String title;
  final String subtitle;
  final IconData apple;
  final CupertinoDynamicColor tint;
  final SettingsGlyph? mark;
  final IconData? icon;
  final List<String> words;
  final Widget? trailing;

  bool hits(String query) => '$title $subtitle ${words.join(' ')}'.toLowerCase().contains(query);
}

/// 설정 첫 화면 — 데스크톱 설정 옆 목록과 같은 차례·묶음·이름·색(design.md 「설정 창」). 맨 위 찾기 칸은 페이지 이름과 그 안의
/// 설정 이름을 함께 찾는다. 새 버전이 있으면 계정 판 아래에 버전 카드가 선다.
/// 좁으면(폰) 줄을 눌러 그 페이지로 들어가고, 페이지가 화면 하나뿐이면(코딩 에이전트·캐릭터) 그 화면을 바로 연다.
/// 넓으면(아이패드·눕힌 폰, `settingsSplit`) 데스크톱처럼 왼쪽 목록 + 오른쪽 페이지 두 칸이다.
class _SettingsScreenState extends State<SettingsScreen> {
  Server get server => widget.server;

  /// 마지막으로 그린 판이 두 칸인지 — 줄을 눌렀을 때 들어갈지 오른쪽 칸을 바꿀지 가른다.
  bool _split = false;

  /// 두 칸일 때 오른쪽에 연 페이지. 처음은 목록 맨 위(데스크톱 설정과 같다).
  _Page _selected = _Page.general;

  final _query = TextEditingController();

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
  String? _profileError;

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
        setState(() {
          _profile = profile;
          _profileError = null;
        });
      }
    } on AccountException catch (e) {
      if (mounted) setState(() => _profileError = e.message);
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

  Widget _pageOf(BuildContext context, _Page page) => Theme(
    data: settingsControlsTheme(Theme.of(context)),
    child: switch (page) {
      _Page.look => LookSettingsScreen(server: server),
      _Page.terminal => const TerminalSettingsScreen(),
      _Page.account => AccountSettingsScreen(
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
      _Page.agents => ClaudeAccountsScreen(server: server),
      _Page.characters => CharacterPicksScreen(server: server, api: _api!),
      _Page.devices => DeviceSettingsScreen(server: server, api: _api),
      _Page.general => GeneralSettingsScreen(server: server, release: _release, trail: _trail),
      _Page.notifications => const NotificationSettingsScreen(),
    },
  );

  Future<void> _go(_Page page) async {
    if (_split) {
      setState(() => _selected = page);
    } else {
      await Navigator.of(context).push(MaterialPageRoute<void>(builder: (context) => _pageOf(context, page)));
    }
    if (page == _Page.notifications && mounted) setState(() => _push = PushBridge.permission());
  }

  /// 페이지로 가는 줄 — 두 칸이면 › 대신 연 페이지를 강조 물로.
  Widget _row(_Entry e, int tone) {
    final apple = isApple(context);
    final dark = Theme.of(context).brightness == Brightness.dark;
    return SettingsRow(
      key: Key(e.key),
      tone: tone,
      mark: apple ? null : e.mark,
      icon: apple ? e.apple : e.icon,
      tint: dark ? e.tint.darkColor : e.tint.color,
      title: e.title,
      subtitle: e.subtitle,
      trailing: e.trailing,
      chevron: !_split,
      selected: _split && _selected == e.page,
      flat: true,
      onTap: () => unawaited(_go(e.page)),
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
      return ColoredBox(
        color: bg,
        child: Row(
          children: [
            SafeArea(
              top: false,
              bottom: false,
              right: false,
              child: SizedBox(width: settingsNavWidth, child: _list()),
            ),
            const VerticalDivider(width: 1, thickness: 1),
            Expanded(child: SafeArea(top: false, bottom: false, left: false, child: _pagePane(bg))),
          ],
        ),
      );
    },
  );

  /// 두 칸의 오른쪽 — 페이지마다 제 길(Navigator)이라 그 안에서 여는 화면(일 권한·기기 이름 …)도 이 칸에 선다.
  /// 머리 빛은 왼쪽 목록이 그리고 여기는 바탕색만(`PlainBackdrop`). 내용 열은 데스크톱처럼 상한 폭으로 가운데.
  /// 알림 띠도 이 칸 것만 이 칸에 — 두 Scaffold 가 한 ScaffoldMessenger 에 붙으면 같은 띠가 양쪽에 뜬다.
  Widget _pagePane(Color bg) => ScaffoldMessenger(
    child: PlainBackdrop(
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
    ),
  );

  Widget _list() {
    return Theme(data: settingsControlsTheme(Theme.of(context)), child: _settingsList());
  }

  Widget _settingsList() {
    final account = server.account;
    final query = _query.text.trim().toLowerCase();
    return TwinBackdrop(
      child: Scaffold(
        backgroundColor: Colors.transparent,
        appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('설정')),
        body: FutureBuilder<AppRelease?>(
          future: _release,
          builder: (context, release) => FutureBuilder<PushPermission?>(
            future: _push,
            builder: (context, push) => ListenableBuilder(
              listenable: Listenable.merge([phoneThemeMode, keyBarLayout]),
              builder: (context, _) {
                final groups = _shown = _groups(release.data, push);
                final hits = [
                  for (final g in groups)
                    for (final e in g)
                      if (e.hits(query)) e,
                ];
                return ListView(
                  padding: const EdgeInsets.fromLTRB(Look.pagePad, 0, Look.pagePad, Look.groupGap * 2),
                  children: [
                    _searchField(),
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
                        padding: const EdgeInsets.only(top: Look.groupGap),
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
                            subtitle: '이 폰의 연결을 끝내고 로그인 화면으로 돌아가요',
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
      if (first != null) unawaited(_go(first.page));
    }

    return Padding(
      padding: const EdgeInsets.only(top: 4),
      child: isApple(context)
          ? CupertinoSearchTextField(
              key: const Key('settings-search'),
              controller: _query,
              placeholder: '설정 찾기',
              onChanged: changed,
              onSubmitted: submit,
            )
          : TextField(
              key: const Key('settings-search'),
              controller: _query,
              textInputAction: TextInputAction.search,
              decoration: InputDecoration(hintText: '설정 찾기', prefixIcon: Icon(Glyphs.search), isDense: true),
              onChanged: changed,
              onSubmitted: submit,
            ),
    );
  }

  /// 데스크톱 옆 목록의 세 묶음 — 앱 일반·연결 기기 / 외형 / 터미널·코딩 에이전트·캐릭터·계정·알림.
  List<List<_Entry>> _groups(AppRelease? release, AsyncSnapshot<PushPermission?> push) {
    final api = _api;
    final fresh = release != null && release.newer;
    final mode = phoneModes.firstWhere((m) => m.$1 == phoneThemeMode.value).$3;
    return [
      [
        _Entry(
          _Page.general,
          'settings-general',
          '앱 일반',
          fresh ? '새 버전 ${release.version} · 눌러서 설치' : (kasaBuild.isEmpty ? '개발 설치 · 앱 아이콘' : '빌드 $kasaBuild · 앱 아이콘'),
          apple: CupertinoIcons.gear_solid,
          tint: CupertinoColors.systemGrey,
          icon: Glyphs.settings_outlined,
          words: const ['버전', '업데이트', '새 버전', '빌드', '앱 아이콘', '설치 기록'],
          trailing: fresh ? const _Pill('새 버전') : null,
        ),
        _Entry(
          _Page.devices,
          'settings-devices',
          '연결 기기',
          api != null ? '기기 이름 · PC 기능 · 비밀 승인 · 브라우저' : 'PC 기능 · 브라우저 · 개발 서버',
          apple: CupertinoIcons.device_laptop,
          tint: CupertinoColors.systemPurple,
          mark: SettingsGlyph.devices,
          words: const ['기기 이름', 'PC 기능', '비밀 승인', 'Face ID', '브라우저', '개발 서버', '덮개', '핫스팟', '잠자기'],
        ),
      ],
      [
        _Entry(
          _Page.look,
          'settings-look',
          '외형',
          '$mode · 색 · 날씨',
          apple: CupertinoIcons.umbrella_fill,
          tint: CupertinoColors.systemIndigo,
          mark: SettingsGlyph.appearance,
          words: const ['밝기', '다크', '어둡게', '밝게', '강조색', '모서리', '날씨', '비'],
        ),
      ],
      [
        _Entry(
          _Page.terminal,
          'settings-terminal',
          '터미널',
          '글자 · 키 줄 · 보이는 키 ${keyBarLayout.value.shown.length}개',
          apple: CupertinoIcons.chevron_right_square_fill,
          tint: CupertinoColors.systemGreen,
          icon: Glyphs.terminal_rounded,
          words: const ['키 줄', '키', 'esc', 'tab', 'ctrl', '글자', '글자 크기', '줄 간격', '행 간격', '폰트'],
        ),
        _Entry(
          _Page.agents,
          'claude-accounts',
          '코딩 에이전트',
          'Claude 계정 · 폰에서 다시 로그인',
          apple: CupertinoIcons.chevron_left_slash_chevron_right,
          tint: CupertinoColors.systemOrange,
          mark: SettingsGlyph.agents,
          words: const ['Claude', '클로드', '로그인', '한도'],
        ),
        if (api != null)
          _Entry(
            _Page.characters,
            'character-picks',
            '캐릭터',
            '캐릭터 테마와 새 창에 나올 캐릭터 · 모든 기기 같이',
            apple: CupertinoIcons.smiley_fill,
            tint: CupertinoColors.systemPink,
            mark: SettingsGlyph.characters,
            words: const ['학생', '테마', '얼굴'],
          ),
        if (api != null)
          _Entry(
            _Page.account,
            'settings-account',
            '계정',
            _accountLine(),
            apple: CupertinoIcons.person_crop_rectangle_fill,
            tint: CupertinoColors.systemBlue,
            mark: SettingsGlyph.account,
            words: const ['로그인', 'Google', '구글', 'GitHub', '깃허브', '아이디', '비밀번호', '일 권한', '프로필', '계정 지우기'],
          ),
        _Entry(
          _Page.notifications,
          'settings-notifications',
          '알림',
          push.connectionState != ConnectionState.done ? '확인하는 중' : push.data?.summary ?? '이 기기에서는 받지 않아요',
          apple: CupertinoIcons.bell_fill,
          tint: CupertinoColors.systemYellow,
          icon: Glyphs.notifications_outlined,
          words: const ['푸시', '소리', '배지', '알림 허용'],
        ),
      ],
    ];
  }

  /// 계정 줄 보조글 — 이어진 로그인 방법. 못 받았으면 그 까닭을 그대로.
  String _accountLine() {
    final profile = _profile;
    if (profile == null) return _profileError ?? '로그인 방법 · 일 권한';
    final ways = [
      for (final p in OAuthProvider.values)
        if (profile.linked(p) != null) p.label,
      if (profile.login != null) '아이디',
    ];
    return ways.isEmpty ? '로그인 방법 · 일 권한' : '${ways.join('·')} 로그인 · 일 권한';
  }
}

/// 맨 위 계정 판 — 계정 사진(없으면 쌍둥이 그림) · 닉네임 · 데스크톱까지 가는 길 · 주소. 누르면 프로필을 바꾼다.
class _AccountCard extends StatelessWidget {
  const _AccountCard({required this.server, this.profile, this.api, this.onTap});

  final Server server;
  final AccountProfile? profile;

  /// 계정 사진을 받는 길. 옛 주소 연결에서는 츠유와 아메를 표시한다.
  final RelayAccountApi Function()? api;
  final VoidCallback? onTap;

  String _path() => switch (server.pathOf(null)) {
    (true, final int ms) => '${_way()} · ${ms}ms',
    (true, null) => _way(),
    (false, _) => '관문 경유 · 직통을 찾는 중',
    null => '관문 경유',
  };

  String _way() => server.relayedOf(null) ? '카사넷 국내 중계' : '카사넷 직통';

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final tone = TwinTone.of(context);
    final dim = theme.textTheme.bodySmall?.copyWith(color: theme.colorScheme.onSurfaceVariant);
    final characterArt = Container(
      width: Look.accountArt,
      height: Look.accountArt,
      decoration: BoxDecoration(
        borderRadius: Look.corners,
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [tone.skyWash, tone.amberWash],
        ),
      ),
      child: const Center(child: TwinsMark(face: Look.markFace)),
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
            size: Look.accountArt,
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
                style: theme.textTheme.titleLarge,
                overflow: TextOverflow.ellipsis,
              ),
              const SizedBox(height: Look.rowGap),
              Text(_path(), style: theme.textTheme.bodySmall),
              Text(server.describe(), style: dim, overflow: TextOverflow.ellipsis),
            ],
          ),
        ),
      ],
    );
    final changes = server.routeChanges;
    final card = Container(
      padding: const EdgeInsets.all(Look.cardPad),
      decoration: tone.cardBox(),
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
