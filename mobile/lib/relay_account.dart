import 'dart:async';
import 'dart:convert';
import 'dart:math';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';

import 'package:http/http.dart' as http;
import 'archive_model.dart';
import 'shared_rooms_model.dart';

const _legacyGateway = 'https://kasaterm.debimarlene.com';
const _kasaPageGateway = 'https://kasaterm.kasa.page';
const defaultGateway = _kasaPageGateway;

Uri? parseGateway(String value) {
  final uri = Uri.tryParse(value.trim());
  if (uri == null ||
      uri.host.isEmpty ||
      uri.userInfo.isNotEmpty ||
      uri.hasQuery ||
      uri.hasFragment ||
      (uri.path.isNotEmpty && uri.path != '/')) {
    return null;
  }
  final loopback = const ['localhost', '127.0.0.1', '::1'].contains(uri.host);
  if (uri.scheme != 'https' && !(uri.scheme == 'http' && loopback)) return null;
  return uri.replace(path: '');
}

bool sameOrigin(Uri a, Uri b) =>
    a.scheme == b.scheme && a.host == b.host && _port(a) == _port(b);

String _gatewayScope(Uri uri) => switch (uri.origin) {
  _kasaPageGateway => _legacyGateway,
  final origin => origin,
};

bool _sameGateway(Uri a, Uri b) =>
    sameOrigin(a, b) ||
    (a.scheme == 'https' &&
        b.scheme == 'https' &&
        a.hasAuthority &&
        b.hasAuthority &&
        _gatewayScope(a) == _gatewayScope(b));

/// dart:io 의 소켓 악수는 `wss://` 주소를 `https://` 로 바꿀 때 포트를 `wss` 기준으로 읽는다. Uri 는 wss 의 기본
/// 포트를 몰라 0 이 넘어오고, 그대로 비교하면 기본 포트 관문(443)으로 가는 계정 화면 소켓이 전부 「주소가 바뀌었다」로
/// 끊긴다. 0 은 그 스킴의 기본 포트로 읽는다.
int _port(Uri u) => u.port != 0
    ? u.port
    : switch (u.scheme) {
        'https' => 443,
        'http' => 80,
        _ => 0,
      };

class AccountSession {
  AccountSession({
    required this.origin,
    required this.account,
    required this.deviceId,
    required this.token,
    this.displayName,
  }) {
    if (parseGateway(origin.toString()) == null ||
        account.isEmpty ||
        deviceId.isEmpty ||
        !RegExp(r'^[A-Za-z0-9._~-]+$').hasMatch(token)) {
      throw const AccountException('로그인 응답을 확인하지 못했어요.');
    }
  }

  final Uri origin;
  final String account;
  final String deviceId;
  final String token;

  /// Google·GitHub 로 가입한 계정은 이름이 `oauth_<hex>` 라 사람에게는 이 값(메일·로그인 이름)을 보인다.
  final String? displayName;
  String get label => displayName?.isNotEmpty == true ? displayName! : account;
  String get scope => '${_gatewayScope(origin)}|$account';
  Uri get root => origin.resolve('/relay/account/');
  List<String> get protocols => ['kasa-relay-account', 'kasa-auth.$token'];

  Map<String, Object> toJson() => {
    'kind': 'account',
    'origin': origin.toString(),
    'account': account,
    'device_id': deviceId,
    'token': token,
    'display_name': ?displayName,
  };

  factory AccountSession.fromJson(Map<String, dynamic> json) => AccountSession(
    origin: Uri.parse(json['origin'] as String),
    account: json['account'] as String,
    deviceId: json['device_id'] as String,
    token: json['token'] as String,
    displayName: json['display_name'] as String?,
  );
}

class AccountException implements Exception {
  const AccountException(this.message, {this.status, this.code});
  final String message;
  final int? status;

  /// 관문이 실어 보낸 `error` 값(`account_not_linked` 등). 없으면 null.
  final String? code;
  @override
  String toString() => message;
}

String accountError(int status) => switch (status) {
  401 => '아이디나 비밀번호를 확인해 주세요. 저장된 로그인은 만료되었을 수 있어요.',
  404 => '이 서버는 계정 로그인을 지원하지 않아요. 서버 업데이트가 필요해요.',
  429 => '로그인 시도가 많아요. 잠시 뒤 다시 시도해 주세요.',
  503 => '계정은 로그인되어 있어요. 연결할 데스크톱을 기다리고 있어요.',
  _ => '서버가 요청을 처리하지 못했어요 ($status).',
};

/// 프로필(닉네임·사진·아이디·비밀번호) 바꾸기의 관문 오류 — 데스크톱 `native_account_profile.rs` 와 같은 말.
String profileError(String? code, int status) => switch (code) {
  'bad_credentials' => '지금 비밀번호가 맞지 않아요.',
  'login_taken' => '이미 누가 쓰는 아이디예요. 다른 아이디를 골라 주세요.',
  'invalid_login' => '아이디는 소문자·숫자·-·_ 로 2~32자예요.',
  'weak_password' => '비밀번호는 $minPasswordChars자 이상으로 해 주세요.',
  'rate_limited' => '시도가 많았어요. 잠시 뒤 다시 해 주세요.',
  'no_password' => '외부 로그인으로 만든 계정이라 비밀번호가 없어요.',
  'invalid_nickname' => '닉네임은 40자까지예요.',
  'invalid_email' => '복구 이메일 주소를 확인해 주세요.',
  'mail_unavailable' => '확인 메일을 보내지 못했어요. 잠시 뒤 다시 시도해 주세요.',
  'password_required' => '지금 비밀번호를 입력해 주세요.',
  'recovery_unavailable' => '이 서버는 비밀번호 찾기를 아직 켜지 않았어요.',
  'not_an_image' || 'too_large' => 'PNG·JPEG 사진을 골라 주세요.',
  _ when status == 404 => '관문이 이 기능을 아직 몰라요. 관문 업데이트가 필요해요.',
  _ => accountError(status),
};

/// 관문 `relay_auth::MIN_PASSWORD_CHARS` 와 같다.
const minPasswordChars = 8;

/// 공급자 사진을 받아도 되는 곳 — 관문 `oauth_accounts::PICTURE_HOSTS` 와 같다.
const pictureHosts = {'avatars.githubusercontent.com', 'lh3.googleusercontent.com'};

Uri? pictureUrl(Object? value) {
  final url = value is String ? Uri.tryParse(value) : null;
  return url != null && url.isScheme('https') && !url.hasPort && url.userInfo.isEmpty && pictureHosts.contains(url.host)
      ? url
      : null;
}

/// 이 계정에 이어진 Google·GitHub 로그인 하나.
class LinkedLogin {
  const LinkedLogin({required this.provider, this.display = '', this.picture});

  final OAuthProvider provider;

  /// 확인된 메일(Google)·로그인 이름(GitHub). 화면에만 쓴다.
  final String display;
  final Uri? picture;
}

/// 계정 사진 — 올린 그림(`rev` 가 판)이거나 공급자 사진 주소.
class ProfileAvatar {
  const ProfileAvatar({required this.source, this.rev, this.url});

  final String source;
  final String? rev;
  final Uri? url;

  bool get uploaded => source == 'upload';
  String get key => uploaded ? 'upload:$rev' : '$url';
}

/// 계정의 얼굴과 로그인 방법(`GET /relay/profile`, docs/account-oauth.md 「Profile」).
class AccountProfile {
  const AccountProfile({
    this.login,
    this.hasPassword = false,
    this.canDelete = false,
    this.canManageRecovery = false,
    this.recoveryEmail,
    this.nickname,
    this.displayName,
    this.avatar,
    this.identities = const [],
  });

  /// 아이디·비밀번호로 들어올 때 치는 아이디. Google·GitHub 로 만든 계정은 없다.
  final String? login;
  final bool hasPassword;
  final bool canDelete;
  final bool canManageRecovery;
  final String? recoveryEmail;
  final String? nickname;
  final String? displayName;
  final ProfileAvatar? avatar;
  final List<LinkedLogin> identities;

  LinkedLogin? linked(OAuthProvider provider) => identities.where((i) => i.provider == provider).firstOrNull;

  /// 사람에게 보일 이름 — 닉네임, 관문 표시 이름, 아이디 차례.
  String? get name => [nickname, displayName, login].whereType<String>().where((n) => n.isNotEmpty).firstOrNull;

  factory AccountProfile.fromJson(Map<String, dynamic> json) {
    String? text(Object? v) => v is String && v.isNotEmpty ? v : null;
    final avatar = json['avatar'];
    final source = avatar is Map ? avatar['source'] : null;
    return AccountProfile(
      login: text(json['login']),
      hasPassword: json['has_password'] == true,
      canDelete: json['can_delete'] == true,
      canManageRecovery: json['can_manage_recovery'] == true,
      recoveryEmail: text(json['recovery_email']),
      nickname: text(json['nickname']),
      displayName: text(json['display_name']),
      avatar: switch (source) {
        'upload' when text((avatar as Map)['rev']) != null => ProfileAvatar(source: 'upload', rev: avatar['rev'] as String),
        'google' || 'github' when pictureUrl((avatar as Map)['url']) != null =>
          ProfileAvatar(source: source as String, url: pictureUrl(avatar['url'])),
        _ => null,
      },
      identities: [
        for (final i in (json['identities'] as List?) ?? const [])
          if (i is Map)
            if (OAuthProvider.values.where((p) => p.id == i['provider']).firstOrNull case final provider?)
              LinkedLogin(provider: provider, display: text(i['display']) ?? '', picture: pictureUrl(i['picture'])),
      ],
    );
  }
}

/// Google·GitHub 로그인의 관문 오류 — 데스크톱 `native_device_account.rs` 의 `safe_error` 와 같은 뜻으로 말한다.
String oauthError(String? code, int status) => switch (code) {
  'setup_required' || 'oauth_unavailable' => '이 서버는 이 로그인 방법을 아직 켜지 않았어요.',
  'account_not_linked' => '이 로그인이 연결된 KASA 계정이 없어요. 기존 계정으로 로그인한 뒤 설정에서 연결해 주세요.',
  'already_linked' => '이미 다른 KASA 계정에 연결된 로그인이에요. 계정은 자동으로 합치지 않아요.',
  'expired' || 'account_changed' || 'link_expired' || 'invalid_grant' => '로그인 요청이 만료되었거나 계정이 바뀌었어요. 다시 시작해 주세요.',
  'cancelled' => '로그인을 취소했어요.',
  'account_disabled' => '막힌 계정이에요. 관리자에게 물어봐 주세요.',
  'bad_credentials' => '아이디나 비밀번호를 확인해 주세요.',
  'signup_disabled' => '이 서버는 새 계정을 받지 않아요. 기존 계정에 연결해 주세요.',
  'rate_limited' => accountError(429),
  'device_mismatch' => '이 폰의 로그인과 요청이 맞지 않아요. 로그아웃 뒤 다시 로그인해 주세요.',
  _ => status == 401 ? '저장된 로그인이 만료되었어요. 다시 로그인해 주세요.' : '로그인을 마치지 못했어요. 연결 상태를 확인하고 다시 시도해 주세요.',
};

enum OAuthProvider {
  google('google', 'Google'),
  github('github', 'GitHub'),
  apple('apple', 'Apple');

  const OAuthProvider(this.id, this.label);
  final String id;
  final String label;
}

/// 연결 한 번에 함께 붙는 그 공급자의 일 권한. Google 은 로그인 신원만 잇는다 — Gmail 범위를 실으면 동의 화면에
/// 「확인되지 않은 앱」 경고가 떠서 걷었다(docs/account-connections.md).
List<String> workFeatures(OAuthProvider provider) => switch (provider) {
  OAuthProvider.google || OAuthProvider.apple => const [],
  OAuthProvider.github => const ['github.pr'],
};

/// 관문이 로그인 결과(일회용 code)를 돌려보내는 이 앱의 주소. iOS 는 ASWebAuthenticationSession 이 이 스킴을 가로챈다.
const oauthRedirectScheme = 'kasaterm';
const oauthRedirectUri = '$oauthRedirectScheme://oauth';

/// 앱 리다이렉트 로그인(RFC 8252)의 비밀. [verifier] 가 없으면 돌아온 code 로 세션을 못 받으니
/// 남이 보낸 링크로 로그인해도 결과는 링크를 만든 쪽이 아니라 이 기기 브라우저로만 돌아온다.
class OAuthRedirect {
  OAuthRedirect._(this.verifier, this.state);

  factory OAuthRedirect.create() => OAuthRedirect._(_random(), _random());

  final String verifier;
  final String state;

  String get challenge => _base64Url(sha256.convert(ascii.encode(verifier)).bytes);

  static final _rng = Random.secure();
  static String _random() => _base64Url(List.generate(32, (_) => _rng.nextInt(256)));
  static String _base64Url(List<int> bytes) => base64Url.encode(bytes).replaceAll('=', '');
}

/// 관문의 Google·GitHub 로그인 요청 하나. `poll_token`·[redirect] 는 이 요청의 결과를 받는 자격이라 메모리에만 둔다.
/// 앱 리다이렉트 요청이면 [redirect] 만, 옛 확인 코드 요청이면 [pollToken]·[userCode] 만 있다.
class OAuthFlow {
  const OAuthFlow({
    required this.provider,
    required this.machineId,
    required this.requestId,
    this.pollToken,
    this.userCode,
    this.redirect,
    required this.authorization,
    required this.expires,
  });

  final OAuthProvider provider;
  final String machineId;
  final String requestId;
  final String? pollToken;

  /// 브라우저 확인 화면에 사람이 넣는 코드. 이 앱에만 보인다 — 링크만 가로챈 사람은 못 넘긴다.
  final String? userCode;
  final OAuthRedirect? redirect;
  final Uri authorization;
  final DateTime expires;

  Map<String, String?> get _poll => {
    'request_id': requestId,
    'poll_token': pollToken,
    'provider': provider.id,
    'kind': 'phone',
    'machine_id': machineId,
  };
}

/// 어느 계정에도 연결 안 된 Google·GitHub 로그인. 새 계정을 만들지 기존 계정에 연결할지 사람이 고른다.
/// [ticket] 은 그 고르기를 관문에 알리는 자격이라 메모리에만 둔다.
class OAuthChoice {
  const OAuthChoice({required this.ticket, required this.provider, required this.display, required this.signup});
  final String ticket;
  final OAuthProvider provider;

  /// 로그인한 메일·아이디. 사람에게 「누가 들어왔나」를 보이는 데만 쓴다.
  final String display;

  /// 새 계정을 받는 서버인가. 아니면 기존 계정 연결만 된다.
  final bool signup;
}

/// 기다리는 중이면 모두 null, 로그인이면 [session], 연결이면 [linked], 계정을 골라야 하면 [choice],
/// 일 권한(GitHub PR)을 붙였으면 [connected]. 일 권한과 함께 로그인도 이 계정에 붙었으면 [linked] 도 참이다.
class OAuthResult {
  const OAuthResult({this.session, this.linked = false, this.choice, this.connected = false, this.installUrl});
  final AccountSession? session;
  final bool linked;
  final OAuthChoice? choice;
  final bool connected;

  /// GitHub 앱이 아직 어느 레포에도 설치되지 않았을 때 열 설치 화면. 관문의 GitHub 앱 주소만 받는다.
  final Uri? installUrl;
  bool get pending => session == null && !linked && choice == null && !connected;
}

/// 계정에 붙인 일 권한과 승인을 기다리는 쓰기(docs/account-connections.md). 토큰은 관문에만 있다.
class WorkList {
  const WorkList({
    this.connections = const [],
    this.pending = const [],
    this.github = false,
    this.installUrl,
  });

  factory WorkList.fromJson(Map<String, dynamic> json) {
    List<Map<String, dynamic>> maps(Object? list) => [
      for (final item in list is List ? list : const []) if (item is Map<String, dynamic>) item,
    ];
    final available = json['available'];
    final install = Uri.tryParse('${json['github_install_url']}');
    return WorkList(
      connections: maps(json['connections']),
      pending: maps(json['pending']),
      github: available is Map && available['github'] == true,
      installUrl: install != null && install.scheme == 'https' && install.host == 'github.com' ? install : null,
    );
  }

  final List<Map<String, dynamic>> connections;
  final List<Map<String, dynamic>> pending;
  final bool github;
  final Uri? installUrl;
}

/// 관문 일 권한 오류 — 데스크톱 `native_work_permissions.rs` 의 `readable` 과 같은 뜻.
String approvalError(String? code, int status) => switch (code) {
  'approver_required' => '승인 자격을 다시 받지 못했어요. 잠시 뒤 다시 눌러 주세요.',
  'digest_mismatch' => '보는 동안 요청이 바뀌었어요. 다시 열어 확인해 주세요.',
  'already_closed' => '이미 다른 곳에서 처리됐어요.',
  'expired' => '시간이 지나 원래 창으로 돌아갔어요.',
  'truncated_cannot_allow' => '원문이 너무 길어 다 못 실었어요. 허락은 원래 창에서 해 주세요.',
  'not_found' => '이미 처리됐거나 사라진 요청이에요.',
  'signature_required' => '이 요청은 Face ID 서명이 있어야 허락돼요.',
  'bad_signature' => '서명이 요청과 맞지 않아요. 다시 열어 확인해 주세요.',
  'key_unknown' => '관문이 이 폰의 승인 열쇠를 몰라요. 설정 → 계정 → 비밀 승인에서 「다시 연결」을 눌러 주세요.',
  'phone_only' => '이 요청은 폰에서만 허락할 수 있어요.',
  'challenge_invalid' => '요청 모양이 맞지 않아요.',
  _ => status == 404 ? '관문이 원격 승인을 아직 몰라요. 관문 업데이트가 필요해요.' : accountError(status),
};

String workError(String? code, int status) => switch (code) {
  'approver_required' => '승인 자격을 다시 받지 못했어요. 잠시 뒤 다시 눌러 주세요.',
  'content_changed' => '보는 동안 내용이 바뀌었어요. 다시 열어 확인해 주세요.',
  'reconnect_required' => '연결이 풀렸어요. 다시 연결해 주세요.',
  'feature_missing' => '이 연결에 그 권한이 없어요. 다시 연결하며 권한을 허용해 주세요.',
  'repo_not_accessible' => '그 레포에 GitHub 앱이 설치되지 않았어요. 앱을 설치한 뒤 다시 승인해 주세요.',
  'provider_rejected' => 'GitHub 이 거절했어요.',
  'result_unknown' => '보냈지만 결과를 못 받았어요. GitHub 에서 확인해 주세요.',
  'not_found' => '이미 처리됐거나 사라진 항목이에요.',
  'setup_required' => '관문에 이 연결이 아직 준비되지 않았어요.',
  _ => status == 404 ? '관문이 이 기능을 아직 몰라요. 관문 업데이트가 필요해요.' : accountError(status),
};

class OAuthProviders {
  const OAuthProviders(
    this.enabled, {
    this.signup = false,
    this.redirect = false,
    this.choose = false,
    this.passwordRecovery = false,
    this.connect = const {},
  });
  final List<OAuthProvider> enabled;

  /// 연결할 때 일 권한(GitHub PR)까지 함께 붙일 수 있는 공급자 id.
  final Set<String> connect;

  /// 처음 보는 Google·GitHub 신원으로 새 계정을 만드는 서버인가.
  final bool signup;

  /// 확인 코드 없이 앱 리다이렉트(PKCE)로 결과를 주는 관문인가. 옛 관문은 코드 흐름만 안다.
  final bool redirect;

  /// 처음 보는 신원을 바로 새 계정으로 만들지 않고 고르게 해 주는 관문인가.
  final bool choose;
  final bool passwordRecovery;
}

class AccountSyncSnapshot {
  const AccountSyncSnapshot(this.revision, this.settings);
  final int revision;
  final Map<String, dynamic> settings;
  factory AccountSyncSnapshot.fromJson(Map<String, dynamic> json) {
    final revision = json['revision'];
    final settings = json['settings'];
    if (revision is! int || revision < 0 || settings is! Map<String, dynamic>) {
      throw const AccountException('계정 설정 응답을 확인하지 못했어요.');
    }
    return AccountSyncSnapshot(revision, settings);
  }
}

class AccountSyncConflict implements Exception {
  const AccountSyncConflict(this.current);
  final AccountSyncSnapshot current;
}

/// A credential belongs to one origin; redirects must never choose its recipient.
///
/// [direct] 가 참인 주소는 앱 안 카사넷 입구(데스크톱 직통)다 — 자격을 싣지 않는다(데스크톱 폰 입구가 관문과 같은
/// 자격을 준다). 입구로 간 GET 이 길에서 끊기면 [fallback] 이 준 관문 주소로 한 번 더 간다. 다른 요청은 다시 보내지
/// 않는다 — 데스크톱이 받았는데 답만 끊겼을 수 있다(키 입력이 두 번 간다).
///
/// 관문 GET 도 길에서 끊기면 한 번 더 간다. 다른 앱에 다녀오면 묶어 둔 연결이 그 사이 끊겨 있는데(iOS 가 멈춘 앱의
/// 소켓을 정리하지 못한다) 다트는 그걸 모르고 집어 쓴다 — 요청은 관문에 닿지도 못하고 「닿지 못했다」가 떴다.
class OriginClient extends http.BaseClient {
  OriginClient(
    this.origin, {
    http.Client? client,
    http.Client Function()? connect,
    this.token,
    this.onUnauthorized,
    this.direct,
    this.fallback,
  }) : _make = client == null ? (connect ?? http.Client.new) : null,
       _inner = client ?? (connect ?? http.Client.new)();
  final Uri origin;
  final String? token;
  final void Function()? onUnauthorized;
  final bool Function(Uri)? direct;
  final Uri? Function(Uri)? fallback;

  /// 연결 묶음을 새로 만드는 법. 밖에서 받은 클라이언트(시험)는 갈아 끼우지 않는다.
  final http.Client Function()? _make;
  http.Client _inner;
  bool _closed = false;

  @override
  Future<http.StreamedResponse> send(http.BaseRequest request) async {
    final viaDirect = direct?.call(request.url) ?? false;
    if (!viaDirect) return _gateway(request);
    try {
      return await _send(request, true);
    } on AccountException {
      rethrow;
    } on http.RequestAbortedException {
      // 부른 쪽이 끊은 요청 — 관문으로 다시 보내면 취소가 취소되지 않는다.
      rethrow;
    } catch (_) {
      final back = fallback?.call(request.url);
      if (back == null || request is! http.Request || request.method != 'GET') rethrow;
      return _gateway(_resend(request, back));
    }
  }

  Future<http.StreamedResponse> sendDirect(http.BaseRequest request) {
    if (direct?.call(request.url) != true) {
      throw const AccountException('카사넷 연결을 확인해 주세요.');
    }
    return _send(request, true);
  }

  Future<http.StreamedResponse> _gateway(http.BaseRequest request) async {
    try {
      return await _send(request, false);
    } on http.RequestAbortedException {
      rethrow;
    } on http.ClientException {
      if (_closed || request is! http.Request || request.method != 'GET') rethrow;
      return _send(_resend(request, request.url), false);
    }
  }

  /// 같은 GET 을 다른 길·새 연결로 한 번 더. 부른 쪽의 끊기 신호(취소·시간 상한)를 옮겨 싣는다 — 빠뜨리면
  /// 첫 길이 실패해 넘어간 요청은 취소해도 끝까지 받는다.
  static http.Request _resend(http.Request request, Uri url) {
    final trigger = request is http.Abortable
        ? (request as http.Abortable).abortTrigger
        : null;
    return (trigger == null
        ? http.Request('GET', url)
        : http.AbortableRequest('GET', url, abortTrigger: trigger))
      ..headers.addAll(request.headers);
  }

  /// 묶어 둔 연결을 버리고 다음 요청부터 새로 맺는다 — 앱이 뒤에 있다 돌아왔을 때. 날아가던 요청은 끊기고
  /// GET 이면 새 묶음으로 한 번 더 간다.
  void freshConnections() {
    final make = _make;
    if (_closed || make == null) return;
    final old = _inner;
    _inner = make();
    old.close();
  }

  Future<http.StreamedResponse> _send(http.BaseRequest request, bool viaDirect) async {
    if (_closed ||
        (!viaDirect && !sameOrigin(origin, request.url)) ||
        request.url.userInfo.isNotEmpty) {
      throw const AccountException('연결 대상이 바뀌었어요. 다시 연결해 주세요.');
    }
    request.followRedirects = false;
    if (token != null && !viaDirect) request.headers['authorization'] = 'Bearer $token';
    final response = await _inner.send(request);
    final bytes = await response.stream.toBytes();
    if (_closed) throw const AccountException('이전 연결이 종료되었어요.');
    if (response.statusCode >= 300 && response.statusCode < 400) {
      throw const AccountException('다른 주소로의 이동을 차단했어요. 서버 주소를 확인해 주세요.');
    }
    if (response.statusCode == 401 && token != null && !viaDirect) onUnauthorized?.call();
    return http.StreamedResponse(
      Stream.value(bytes),
      response.statusCode,
      headers: response.headers,
      contentLength: bytes.length,
      reasonPhrase: response.reasonPhrase,
      request: request,
    );
  }

  @override
  void close() {
    _closed = true;
    _inner.close();
  }
}

enum AccountDeletionStatus { pending, complete }

String newDeletionReceipt() {
  final bytes = List.generate(16, (_) => OAuthRedirect._rng.nextInt(256));
  bytes[6] = (bytes[6] & 0x0f) | 0x40;
  bytes[8] = (bytes[8] & 0x3f) | 0x80;
  final hex = bytes.map((value) => value.toRadixString(16).padLeft(2, '0')).join();
  return '${hex.substring(0, 8)}-${hex.substring(8, 12)}-${hex.substring(12, 16)}-'
      '${hex.substring(16, 20)}-${hex.substring(20)}';
}

class RelayAccountApi {
  RelayAccountApi(this.origin, {http.Client? client, AccountSession? session})
    : _client = OriginClient(origin, client: client, token: session?.token) {
    if (parseGateway(origin.toString()) == null ||
        (session != null && !_sameGateway(origin, session.origin))) {
      _client.close();
      throw const AccountException('안전한 서버 주소를 입력해 주세요.');
    }
  }
  final Uri origin;
  final http.Client _client;
  void freshConnections() => (_client as OriginClient).freshConnections();

  Future<Map<String, dynamic>> _request(
    String path, {
    Map<String, Object?>? body,
    String Function(String? code, int status)? error,
    bool delete = false,
    Map<String, String> headers = const {},
    String? method,
    List<int>? bytes,
    bool acceptPending = false,
  }) async {
    try {
      final uri = origin.resolve('/relay/$path');
      Future<http.Response> custom(String method) async {
        final request = http.Request(method, uri)..headers.addAll(headers);
        if (bytes != null) {
          request.headers['content-type'] = 'application/octet-stream';
          request.bodyBytes = bytes;
        } else if (body != null) {
          request.headers['content-type'] = 'application/json';
          request.body = jsonEncode(body);
        }
        return http.Response.fromStream(await _client.send(request));
      }

      final response =
          await (method != null
                  ? custom(method)
                  : delete
                  ? _client.delete(uri, headers: headers)
                  : body == null
                  ? _client.get(uri, headers: headers)
                  : _client.post(
                      uri,
                      headers: {'content-type': 'application/json', ...headers},
                      body: jsonEncode(body),
                    ))
              .timeout(const Duration(seconds: 30));
      if (response.statusCode != 200 && !(acceptPending && response.statusCode == 202)) {
        String? code;
        String? detail;
        try {
          final json = jsonDecode(utf8.decode(response.bodyBytes)) as Map;
          final e = json['error'];
          if (e is String && RegExp(r'^[a-z_]{1,40}$').hasMatch(e)) code = e;
          if (json['detail'] case final String d) detail = d.length > 300 ? d.substring(0, 300) : d;
        } catch (_) {}
        final message = (error ?? (_, status) => accountError(status))(code, response.statusCode);
        throw AccountException(
          detail == null ? message : '$message — $detail',
          status: response.statusCode,
          code: code,
        );
      }
      final json = jsonDecode(utf8.decode(response.bodyBytes));
      if (json is! Map<String, dynamic>) throw const FormatException();
      return json;
    } on AccountException {
      rethrow;
    } on FormatException {
      throw const AccountException('서버 응답을 읽지 못했어요. 서버 버전을 확인해 주세요.');
    } catch (_) {
      throw const AccountException('서버에 연결하지 못했어요. 네트워크와 서버 주소를 확인해 주세요.');
    }
  }

  Future<AccountSession> login(String account, String password) async {
    final json = await _request(
      'login',
      body: {
        'account': account.trim(),
        'password': password,
        'kind': 'phone',
        'label': '카사모바일',
      },
    );
    try {
      return AccountSession(
        origin: origin,
        account: json['account'] as String,
        deviceId: json['device_id'] as String,
        token: json['token'] as String,
      );
    } catch (_) {
      throw const AccountException('로그인 응답을 확인하지 못했어요.');
    }
  }

  /// 관문이 켜 둔 Google·GitHub 로그인. 옛 관문·끊김이면 빈 목록.
  Future<OAuthProviders> oauthProviders() async {
    try {
      final json = await _request('oauth/providers');
      final enabled = {
        for (final p in json['providers'] as List? ?? const [])
          if (p is Map && p['enabled'] == true) p['id'],
      };
      return OAuthProviders(
        [for (final p in OAuthProvider.values) if (enabled.contains(p.id)) p],
        signup: json['signup_enabled'] == true,
        redirect: json['redirect_login'] == true,
        choose: json['choose_account'] == true,
        passwordRecovery: json['password_recovery'] == true,
        connect: {
          if (json['connect'] case final Map<String, dynamic> c)
            for (final p in OAuthProvider.values)
              if (c[p.id] == true) p.id,
        },
      );
    } on AccountException {
      return const OAuthProviders([]);
    }
  }

  /// [link] 면 지금 로그인한 계정에 이 로그인 방법을 더한다(기기 토큰이 실려야 한다), 아니면 그 신원으로 로그인.
  /// [redirect] 면(이 기기가 시스템 로그인 창을 띄울 수 있으면) 관문이 아는 한 확인 코드 없는 앱 리다이렉트로 시작한다.
  ///
  /// [connect] 를 주면(`github.pr`) 로그인 대신 지금 계정에 일 권한을 붙인다 — 공급자 토큰이
  /// 이 기기 verifier 로만 넘어가게 앱 리다이렉트가 있어야 한다.
  ///
  /// [work] 면 연결([link])할 때 관문이 받을 수 있는 한 그 공급자의 일 권한도 같은 허용으로 붙인다.
  /// 옛 관문·준비 안 된 공급자는 로그인 연결만 한다.
  Future<OAuthFlow> oauthStart(
    OAuthProvider provider,
    String machineId, {
    bool link = false,
    bool redirect = false,
    List<String> connect = const [],
    bool work = false,
  }) async {
    if (connect.isNotEmpty) link = true;
    final can = redirect || !link ? await oauthProviders() : const OAuthProviders([]);
    final r = redirect && can.redirect ? OAuthRedirect.create() : null;
    if (link && work && connect.isEmpty && r != null && can.connect.contains(provider.id)) {
      connect = workFeatures(provider);
    }
    if (connect.isNotEmpty && r == null) {
      throw const AccountException('이 서버나 기기는 연결 창을 열 수 없어요. 관문·앱 업데이트가 필요해요.');
    }
    final json = await _request(
      'oauth/start',
      body: {
        'provider': provider.id,
        'kind': 'phone',
        'label': '카사모바일',
        'machine_id': machineId,
        'link': link,
        if (!link && can.choose) 'choose': true,
        if (connect.isNotEmpty) 'connect': connect,
        if (r != null) ...{
          'code_challenge': r.challenge,
          'code_challenge_method': 'S256',
          'redirect_uri': oauthRedirectUri,
          'state': r.state,
        },
      },
      error: oauthError,
    );
    final url = Uri.tryParse('${json['authorization_url']}');
    final (id, poll, code, ttl) = (json['request_id'], json['poll_token'], json['user_code'], json['expires_in']);
    // 확인 화면은 관문 자신의 주소여야 한다 — 다른 곳으로 보내는 응답은 따르지 않는다.
    if (url == null ||
        id is! String ||
        !RegExp(r'^[A-Za-z0-9_-]+$').hasMatch(id) ||
        !_sameGateway(url, origin) ||
        url.userInfo.isNotEmpty ||
        url.hasQuery ||
        url.hasFragment ||
        url.path != '/relay/oauth/authorize/$id' ||
        ttl is! int ||
        (r == null && (poll is! String || code is! String))) {
      throw const AccountException('로그인 요청 응답을 확인하지 못했어요.');
    }
    return OAuthFlow(
      provider: provider,
      machineId: machineId,
      requestId: id,
      pollToken: r == null ? poll as String : null,
      userCode: r == null ? code as String : null,
      redirect: r,
      authorization: url,
      expires: DateTime.now().add(Duration(seconds: ttl)),
    );
  }

  /// 시스템 로그인 창이 [back] 으로 돌아오면 그 일회용 code 를 verifier 와 함께 세션으로 바꾼다.
  Future<OAuthResult> oauthRedeem(OAuthFlow flow, Uri back) async {
    final r = flow.redirect;
    final q = back.queryParameters;
    if (r == null || back.scheme != oauthRedirectScheme || q['state'] != r.state) {
      throw const AccountException('로그인 응답을 확인하지 못했어요.');
    }
    if (q['error'] case final e?) {
      throw AccountException(oauthError(e == 'access_denied' ? 'cancelled' : 'oauth_unavailable', 400));
    }
    final code = q['code'];
    if (code == null || code.isEmpty) throw const AccountException('로그인 응답을 확인하지 못했어요.');
    final json = await _request(
      'oauth/token',
      body: {'code': code, 'code_verifier': r.verifier, 'redirect_uri': oauthRedirectUri},
      error: oauthError,
    );
    final result = _oauthResult(json);
    if (result.pending) throw const AccountException('로그인 응답을 확인하지 못했어요.');
    return result;
  }

  Future<OAuthResult> oauthPoll(OAuthFlow flow) async =>
      _oauthResult(await _request('oauth/poll', body: flow._poll, error: oauthError));

  /// 고른 대로 — 새 계정을 만든다.
  Future<AccountSession> oauthSignup(OAuthChoice choice) =>
      _session(_request('oauth/signup', body: {'ticket': choice.ticket}, error: oauthError));

  /// 고른 대로 — 기존 계정의 비밀번호를 이번 한 번 확인하고 이 로그인을 그 계정에 연결한다.
  /// 비밀번호가 틀리면 [AccountException.code] 가 `bad_credentials` 이고 같은 [choice] 로 다시 할 수 있다.
  Future<AccountSession> oauthClaim(OAuthChoice choice, String account, String password) => _session(
    _request(
      'oauth/claim',
      body: {'ticket': choice.ticket, 'account': account.trim(), 'password': password},
      error: oauthError,
    ),
  );

  Future<AccountSession> _session(Future<Map<String, dynamic>> response) async {
    final session = _oauthResult(await response).session;
    if (session == null) throw const AccountException('로그인 응답을 확인하지 못했어요.');
    return session;
  }

  OAuthResult _oauthResult(Map<String, dynamic> json) {
    switch (json['status']) {
      case 'linked':
        return const OAuthResult(linked: true);
      case 'connected':
        final install = Uri.tryParse('${json['install_url'] ?? ''}');
        // 관문 자신의 GitHub 앱 설치 화면만 연다.
        final github = install != null && install.isScheme('https') && install.host == 'github.com';
        return OAuthResult(
          connected: true,
          linked: json['linked'] == true,
          installUrl: github && install.path.startsWith('/apps/') ? install : null,
        );
      case 'choose':
        final (ticket, provider, display) = (json['ticket'], json['provider'], json['display']);
        final which = OAuthProvider.values.where((p) => p.id == provider).firstOrNull;
        if (ticket is! String || ticket.isEmpty || which == null) {
          throw const AccountException('로그인 응답을 확인하지 못했어요.');
        }
        return OAuthResult(
          choice: OAuthChoice(
            ticket: ticket,
            provider: which,
            display: display is String ? display : '',
            signup: json['signup_enabled'] == true,
          ),
        );
      case 'complete':
        try {
          return OAuthResult(
            session: AccountSession(
              origin: origin,
              account: json['account'] as String,
              deviceId: json['device_id'] as String,
              token: json['token'] as String,
              displayName: json['display_name'] as String?,
            ),
          );
        } on AccountException {
          rethrow;
        } catch (_) {
          throw const AccountException('로그인 응답을 확인하지 못했어요.');
        }
      default:
        return const OAuthResult();
    }
  }

  Future<AccountProfile> profile() async =>
      AccountProfile.fromJson(await _request('profile', error: profileError));

  /// `nickname` 은 빈 글이면 지운다. `avatar` 는 `google`·`github`(올린 사진을 지운다)·`auto`.
  Future<AccountProfile> updateProfile({String? nickname, String? avatar}) async => AccountProfile.fromJson(
    await _request(
      'profile',
      method: 'PATCH',
      body: {'nickname': ?nickname, 'avatar': ?avatar},
      error: profileError,
    ),
  );

  /// 정사각으로 줄인 PNG·JPEG 한 장을 계정 사진으로 올린다.
  Future<AccountProfile> uploadAvatar(List<int> image) async =>
      AccountProfile.fromJson(await _request('profile/avatar', method: 'PUT', bytes: image, error: profileError));

  Future<AccountProfile> removeAvatar() async =>
      AccountProfile.fromJson(await _request('profile/avatar', delete: true, error: profileError));

  /// 올린 계정 사진. 기기 자격증명으로만 받는다.
  Future<Uint8List> avatarImage() async {
    final response = await _client.get(origin.resolve('/relay/profile/avatar')).timeout(const Duration(seconds: 30));
    if (response.statusCode != 200 || !(response.headers['content-type'] ?? '').startsWith('image/')) {
      throw AccountException(profileError(null, response.statusCode), status: response.statusCode);
    }
    return response.bodyBytes;
  }

  Future<AccountProfile> changeLogin(String password, String login) async => AccountProfile.fromJson(
    await _request('profile/login', body: {'password': password, 'login': login.trim().toLowerCase()}, error: profileError),
  );

  Future<void> changePassword(String password, String newPassword) =>
      _request('profile/password', body: {'password': password, 'new_password': newPassword}, error: profileError);

  Future<AccountDeletionStatus> deleteAccount(String receipt, {String? password}) async {
    AccountDeletionStatus? status;
    AccountException? networkError;
    try {
      status = _deletionStatus(await _request(
        'profile/delete',
        body: {'confirm': true, 'receipt': receipt, 'password': ?password},
        error: profileError,
        acceptPending: true,
      ));
    } on AccountException catch (error) {
      if (error.status != null) rethrow;
      networkError = error;
    }
    for (var attempt = 0; attempt < 4 && status != AccountDeletionStatus.complete; attempt++) {
      await Future<void>.delayed(const Duration(milliseconds: 650));
      try {
        status = await deletionStatus(receipt).timeout(const Duration(seconds: 2));
      } on AccountException {
        // A lost POST response can still leave a durable deletion request.
      } on TimeoutException {
        // Keep the last confirmed status.
      }
    }
    return status ?? (throw (networkError ?? const AccountException('계정 삭제 상태를 확인하지 못했어요.')));
  }

  Future<AccountDeletionStatus> deletionStatus(String receipt) async => _deletionStatus(
    await _request(
      'profile/delete/status',
      headers: {'x-kasa-deletion-receipt': receipt},
      acceptPending: true,
    ),
  );

  AccountDeletionStatus _deletionStatus(Map<String, dynamic> response) =>
      switch (response['status']) {
        'complete' => AccountDeletionStatus.complete,
        'pending' => AccountDeletionStatus.pending,
        _ => throw const AccountException('계정 삭제 상태를 확인하지 못했어요.'),
      };

  Future<void> requestRecoveryEmail(String email, String password) => _request(
    'profile/recovery-email',
    body: {'email': email.trim(), 'password': password},
    error: profileError,
    acceptPending: true,
  );

  Future<WorkList> work() async =>
      WorkList.fromJson(await _request('connections', error: workError));

  /// 끊기 — 관문이 공급자 쪽 권한도 돌려준다. 돌려준 게 확인되면 true.
  Future<bool> disconnect(String id) async =>
      (await _request('connections/${Uri.encodeComponent(id)}', delete: true, error: workError))['provider_revoked'] ==
      true;

  Future<void> reject(String id) =>
      _request('connections/pending/${Uri.encodeComponent(id)}/reject', body: const {}, error: workError);

  /// 이 화면이 보여 준 내용([digest]) 그대로 실행한다. [approver] 는 이 앱 실행 동안만 메모리에 있는 승인 열쇠다.
  Future<Map<String, dynamic>> approve(String id, String digest, String approver) async {
    Future<Map<String, dynamic>> once() => _request(
      'connections/pending/${Uri.encodeComponent(id)}/approve',
      body: {'digest': digest},
      headers: {'x-kasa-approver': approver},
      error: workError,
    );
    Future<void> register() => _request('connections/approver', body: {'key': approver}, error: workError);
    if (!_registered.contains(approver)) {
      await register();
      _registered.add(approver);
    }
    try {
      return await once();
    } on AccountException catch (e) {
      // 관문이 재시작하면 열쇠를 잊는다 — 한 번 다시 등록하고 다시 묻는다.
      if (e.code != 'approver_required') rethrow;
      await register();
      return once();
    }
  }

  static final _registered = <String>{};

  /// 계정의 원격 승인 요청 목록. [since] 가 지금 판과 같으면 바뀔 때까지 [wait] 초 붙든다(긴 폴링).
  Future<Map<String, dynamic>> approvals({int? since, int wait = 0}) => _request(
    'approvals?wait=$wait${since == null ? '' : '&since=$since'}',
    error: approvalError,
  );

  /// 이 화면이 보인 요청([digest]) 그대로 결정한다. [approver] 는 이 앱 실행 동안만 메모리에 있는 승인 열쇠다.
  /// 비밀 요청 허락이면 [key]·[sig](Face ID 로 푼 승인 열쇠의 서명)를 함께 싣는다.
  Future<Map<String, dynamic>> decideApproval(
    String id,
    String digest,
    bool allow,
    String approver, {
    String? key,
    String? sig,
  }) async {
    Future<Map<String, dynamic>> once() => _request(
      'approvals/${Uri.encodeComponent(id)}/decide',
      body: {'decision': allow ? 'allow' : 'deny', 'digest': digest, 'key': ?key, 'sig': ?sig},
      headers: {'x-kasa-approver': approver},
      error: approvalError,
    );
    Future<void> register() => _request('approvals/approver', body: {'key': approver}, error: approvalError);
    if (!_approvalRegistered.contains(approver)) {
      await register();
      _approvalRegistered.add(approver);
    }
    try {
      return await once();
    } on AccountException catch (e) {
      if (e.code != 'approver_required') rethrow;
      await register();
      return once();
    }
  }

  static final _approvalRegistered = <String>{};

  /// 이 폰의 승인 열쇠 공개키를 관문에 맡긴다(기기당 하나 — 갈아 끼운다). 맥이 지문을 맞춰 보고 믿어야 쓰인다.
  Future<String> registerApprovalKey(String public) async {
    final json = await _request('approvals/keys', body: {'public': public}, error: approvalError);
    final key = json['key'];
    return key is Map && key['id'] is String ? key['id'] as String : '';
  }

  Future<void> deleteApprovalKey() => _request('approvals/keys', delete: true, error: approvalError);

  /// 원격 승인 알림을 이 폰으로 — 관문이 계정 기기 기록에 묶어 둔다(폐기하면 안 간다).
  Future<void> registerApprovalPush(String token, String env) =>
      _request('approvals/push', body: {'token': token, 'env': env}, error: approvalError);

  Future<void> unregisterApprovalPush() => _request('approvals/push', delete: true, error: approvalError);

  Future<void> oauthCancel(OAuthFlow flow) async {
    // 리다이렉트 요청은 거둘 자격이 없다 — 아무도 code 를 안 바꾸면 관문에서 10분 뒤 사라진다.
    if (flow.pollToken == null) return;
    try {
      await _request('oauth/cancel', body: flow._poll);
    } on AccountException {
      // 이미 끝났거나 만료된 요청 — 관문에서도 10분이면 사라진다.
    }
  }

  Future<void> verify(AccountSession session) async {
    final json = await _request('whoami');
    if (json['ok'] != true ||
        json['account'] != session.account ||
        json['device_id'] != session.deviceId ||
        json['kind'] != 'phone') {
      throw const AccountException(
        '저장된 로그인과 서버 계정이 달라요. 다시 로그인해 주세요.',
        status: 401,
      );
    }
  }

  Future<List<Map<String, dynamic>>> devices() async {
    final json = await _request('devices');
    return (json['devices'] as List? ?? [])
        .whereType<Map<String, dynamic>>()
        .toList();
  }

  Future<void> logout() async {
    await _request('logout', body: {});
  }

  Future<ArchiveCatalog> conversations() async => ArchiveCatalog.fromJson(await _request('conversations', error: archiveError));

  Future<ArchiveChunk> conversationChunk(ArchiveEntry entry, int offset) async => ArchiveChunk.fromJson((await _request(
    'conversations/${Uri.encodeComponent(entry.id)}?generation=${Uri.encodeComponent(entry.generation)}&offset=$offset&end=${entry.bytes}', error: archiveError,
  ))['chunk']);

  Future<void> setConversationSync(bool enabled) async {
    await _request('conversations/settings', method: 'PUT', body: {'enabled': enabled}, error: archiveError);
  }

  Future<void> deleteConversation(String id) async {
    await _request('conversations/${Uri.encodeComponent(id)}', delete: true, error: archiveError);
  }

  Future<ArchiveEntry> restoreConversation(String id) async => ArchiveEntry.fromJson((await _request(
    'conversations/${Uri.encodeComponent(id)}/restore', body: const {}, error: archiveError,
  ))['conversation']);

  static String _room(String id) => 'shared-rooms/${Uri.encodeComponent(id)}';

  Future<Map<String, dynamic>> _shared(String path, {Map<String, Object?>? body, String? method, bool delete = false}) =>
      _request(path, body: body, method: method, delete: delete, error: sharedError);

  Future<List<SharedRoom>> sharedRooms() async => sharedRoomsFrom(await _shared('shared-rooms'));

  Future<SharedRoom> sharedRoom(String id) async => SharedRoom.fromJson((await _shared(_room(id)))['room']);

  /// 같은 폼의 재시도는 같은 [requestId] 라 방이 두 번 생기지 않는다.
  Future<SharedRoom> createSharedRoom(String title, {required bool allowFork, required String requestId}) async => SharedRoom.fromJson(
    (await _shared('shared-rooms', body: {'title': title, 'allow_fork': allowFork, 'request_id': requestId}))['room'],
  );

  Future<SharedRoom> updateSharedRoom(String id, int expectedRevision, {String? title, bool? allowFork}) async =>
      SharedRoom.fromJson((await _shared(
        _room(id),
        method: 'PATCH',
        body: {'expected_revision': expectedRevision, 'title': ?title, 'allow_fork': ?allowFork},
      ))['room']);

  Future<void> deleteSharedRoom(String id) => _shared(_room(id), delete: true);

  /// 관문 기본값(24시간·1회)으로 발급한다. 원문 코드는 이 응답에만 있다.
  Future<SharedInvite> createSharedInvite(String roomId) async =>
      SharedInvite.fromJson((await _shared('${_room(roomId)}/invites', body: const {}))['invite']);

  Future<void> revokeSharedInvite(String roomId, String inviteId) =>
      _shared('${_room(roomId)}/invites/${Uri.encodeComponent(inviteId)}', delete: true);

  Future<SharedRoom?> acceptSharedInvite(String token) async {
    final room = (await _shared('shared-room-invites/accept', body: {'token': token}))['room'];
    return room == null ? null : SharedRoom.fromJson(room);
  }

  Future<void> removeSharedMember(String roomId, String account) =>
      _shared('${_room(roomId)}/members/${Uri.encodeComponent(account)}', delete: true);

  Future<SharedContent> sharedContent(String roomId, String sessionId, {required String generation, required int offset, int? end}) async {
    final query = Uri(queryParameters: {'generation': generation, 'offset': '$offset', 'end': ?end?.toString()}).query;
    return SharedContent.fromJson(
      (await _shared('${_room(roomId)}/sessions/${Uri.encodeComponent(sessionId)}/content?$query'))['content'],
    );
  }

  /// 같은 [requestId] 로 다시 부르면 관문이 같은 사본을 돌려준다.
  Future<SharedForkInfo> createSharedFork(String roomId, String sessionId, {required String checkpointId, required String requestId}) async =>
      SharedForkInfo.fromJson((await _shared(
        '${_room(roomId)}/sessions/${Uri.encodeComponent(sessionId)}/fork',
        body: {'checkpoint_id': checkpointId, 'request_id': requestId},
      ))['fork']);

  Future<AccountSyncSnapshot> readSync() async =>
      AccountSyncSnapshot.fromJson(await _request('account-sync'));

  Future<AccountSyncSnapshot> setMobileTheme(int revision, String mode) {
    if (!const ['light', 'dark', 'system'].contains(mode)) {
      throw const AccountException('지원하지 않는 테마예요.');
    }
    return patchSync(
      revision,
      {'mobile_theme_mode': mode},
      failure: '계정 테마를 저장하지 못했어요. 연결을 확인해 주세요.',
    );
  }

  /// 옵트인 키(`weather` 등)는 이름을 대야 보인다 — 관문이 [keys] 를 모르면(옛 관문) 그 키만 빠진다.
  Future<AccountSyncSnapshot> readSyncWith(List<String> keys) async {
    try {
      final response = await _client
          .get(origin.resolve('/relay/account-sync'), headers: {_syncKeys: keys.join(',')})
          .timeout(const Duration(seconds: 15));
      if (response.statusCode != 200) {
        throw AccountException(accountError(response.statusCode), status: response.statusCode);
      }
      return AccountSyncSnapshot.fromJson(jsonDecode(utf8.decode(response.bodyBytes)) as Map<String, dynamic>);
    } on AccountException {
      rethrow;
    } catch (_) {
      throw const AccountException('계정 설정을 받지 못했어요. 연결을 확인해 주세요.');
    }
  }

  /// 계정 설정 몇 칸을 바꾼다. 다른 기기가 먼저 바꿨으면 [AccountSyncConflict] 에 지금 값을 싣는다.
  Future<AccountSyncSnapshot> patchSync(
    int revision,
    Map<String, Object?> settings, {
    List<String> keys = const [],
    String failure = '계정에 저장하지 못했어요. 연결을 확인해 주세요.',
  }) async {
    try {
      final response = await _client
          .patch(
            origin.resolve('/relay/account-sync'),
            headers: {'content-type': 'application/json', if (keys.isNotEmpty) _syncKeys: keys.join(',')},
            body: jsonEncode({
              'expected_revision': revision,
              'settings': settings,
              'machines': {},
            }),
          )
          .timeout(const Duration(seconds: 15));
      if (response.statusCode != 200 && response.statusCode != 409) {
        throw AccountException(
          accountError(response.statusCode),
          status: response.statusCode,
        );
      }
      final json =
          jsonDecode(utf8.decode(response.bodyBytes)) as Map<String, dynamic>;
      if (response.statusCode == 409) {
        throw AccountSyncConflict(
          AccountSyncSnapshot.fromJson(json['current'] as Map<String, dynamic>),
        );
      }
      return AccountSyncSnapshot.fromJson(json);
    } on AccountException {
      rethrow;
    } on AccountSyncConflict {
      rethrow;
    } catch (_) {
      throw AccountException(failure);
    }
  }

  /// 데스크톱 `account_sync::schema::KEYS_HEADER` 와 같은 이름.
  static const _syncKeys = 'x-kasa-sync-keys';

  void close() => _client.close();
}
