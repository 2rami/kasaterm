import 'dart:async';
import 'dart:convert';
import 'dart:math' show Random;
import 'dart:typed_data';
import 'package:flutter/foundation.dart' show Listenable, compute, visibleForTesting;
import 'package:http/http.dart' as http;

import 'app_release.dart';
import 'claude_login.dart';
import 'conversation.dart' show ModLive;
import 'device_shape.dart' show originFrom;
import 'device_tint.dart';
import 'home_fit.dart';
import 'kasanet.dart';
import 'kasanet_native.dart';
import 'machine_look.dart';
import 'pane_info.dart' show PaneInfoAnswer, paneInfoSchema;
import 'relay_account.dart';
import 'share_link.dart' show ShareAccess;
import 'shell_blocks.dart' show TreeEntry;

/// 사용자에게 보여도 되는 오류 — 주소(slug)가 들어 있지 않다.
class ServerException implements Exception {
  const ServerException(this.message, {this.status, this.code});
  final String message;
  final String? code;

  /// HTTP 응답 번호 — 닿기는 했을 때만. 404 는 「그 길이 없는 이전 버전」이라 부르는 쪽이 가른다.
  final int? status;

  @override
  String toString() => message;
}

class Pane {
  const Pane({
    required this.id,
    required this.name,
    required this.title,
    required this.status,
    required this.window,
    required this.cwd,
    this.slug,
    this.userName,
    this.color,
    this.model,
    this.effort,
    this.machine,
    this.kind,
    this.waitingFor,
    this.waitingSecs,
    this.error,
    this.idleSecs,
    this.doneUntilMs,
    this.reportedFailure = false,
    this.busySecs,
    this.closed = false,
    this.undocked = false,
    this.session,
    this.harness,
    this.surfaceKey,
    this.agentSessionId,
    this.notificationId,
    this.mirrorOf,
    this.contextPct,
    this.compactPct,
    this.branch,
    this.modelLabel,
    this.effortLabel,
    this.doing,
    this.background = const [],
    this.subagents = const [],
  });

  final String id;
  final String name;
  final String title;
  final String status;
  final int window;
  final String cwd;
  final String? slug;
  final String? userName;
  final String? color;
  final String? model;
  final String? effort;

  /// 다른 기계의 pane 이면 그 기계 route — 요청마다 `m/<route>/` 접두가 붙는다.
  /// 새 서버는 `~<stable id>`, 옛 서버는 표시 이름이다.
  final String? machine;

  /// 무엇을 기다리나 — permission(승인) · question(질문·선택) · idle(답 없이 방치).
  /// 사람을 부르는 것은 앞의 둘뿐이다([needsYou]).
  final String? kind;
  final String? waitingFor;

  /// 사람을 기다린 지 몇 초. 이전 버전 기기는 안 준다.
  final int? waitingSecs;

  /// 턴이 오류로 멈췄을 때 데스크톱이 본 실제 문구(한도·재설정 시각, API 오류, 로그인 만료).
  /// 그 칸의 `status` 는 `idle` 로 오므로 이것이 있어야 「쉬는 중」과 「멈춤」이 갈린다.
  final String? error;

  /// 쉬기 시작한 지 몇 초.
  final int? idleSecs;
  final int? doneUntilMs;
  final bool reportedFailure;

  /// 도는 중에 들어온 지 몇 초 — 목록 줄 띠 끝의 시간. 데스크톱 배치도 칸과 같은 판정이다.
  final int? busySecs;

  /// 닫았지만 살아 있는 pane(데스크톱의 되살리기 목록) — 방에 없다.
  final bool closed;

  /// 별도 OS 창으로 뗀 pane — 방은 떠나온 방 그대로지만 배치도 칸엔 없다.
  final bool undocked;

  /// `/rename` 으로 붙인 세션 이름 — 데스크톱 pane 머리의 그것. codex 는 없다.
  final String? session;

  /// claude·codex — 상태줄 앞의 작은 로고.
  final String? harness;
  final String? surfaceKey;
  final String? agentSessionId;
  final int? notificationId;

  /// 이 자리가 다른 기계 pane 의 거울이면 그 기계 이름. 몸통은 저쪽에 있다.
  final String? mirrorOf;
  final int? contextPct;

  /// compact(대화 압축) 진행률 — 상태가 `compacting` 일 때만 온다.
  final int? compactPct;
  final String? branch;

  /// 사람 말로 다듬은 모델 이름(「Fable 5.1 1M」)과 effort — 상태줄 재료.
  final String? modelLabel;
  final String? effortLabel;

  /// 지금 하는 일 — 최신 도구 라벨(「Bash cargo check」·「Edit hub.dart」). 작업 중일 때만 뜻이 있다.
  final String? doing;

  /// 아직 안 끝난 백그라운드 셸·감시의 설명. 작업 중 표시가 이것 때문일 때가 많다 —
  /// 감시 알림이 대화에 들어와 「움직이는 중」으로 보인다(2026-09-08 지시).
  final List<String> background;

  /// 도는 서브에이전트의 설명.
  final List<String> subagents;

  /// 뒤에서 도는 일의 이름 — 백그라운드 셸·감시, 그다음 서브에이전트.
  List<String> get behindNames => [
    for (final s in [...background, ...subagents])
      if (s.trim().isNotEmpty) s.trim().split('\n').first,
  ];

  bool get hasRunningSubagents => !closed && subagents.isNotEmpty;

  /// 뒤에서 도는 일이 있나 — 데스크톱 `bg_active` 와 같은 재료(백그라운드 셸·Monitor·서브에이전트 목록은
  /// 데스크톱 판정이 보는 기록 꼬리·훅·mod 를 합친 것이다).
  bool get bgActive => !closed && (background.isNotEmpty || subagents.isNotEmpty);

  // A recycled %N must not inherit another pane's hidden or selected state.
  String get viewKey => '${surfaceKey?.isNotEmpty == true ? 's' : 'e'}:${jsonEncode([machine ?? '', surfaceKey?.isNotEmpty == true ? surfaceKey : id])}';

  /// 작업 중일 때 정확한 한 마디. 백그라운드가 있으면 그 설명이 먼저다 — 최신 도구
  /// 라벨은 턴이 끝난 뒤에도 남아, 감시만 도는 pane 에 옛 「Edit …」가 붙는다.
  String get busyLabel => busyDetail ?? '하는 중';

  /// 「하는 중」 뒤에 붙는 사정. 모르면 null.
  String? get busyDetail {
    final context = busyContext;
    if (context != null) return context;
    final d = doing ?? '';
    return d.isEmpty ? null : d;
  }

  /// [busyDetail] 에서 최신 도구 라벨을 뺀 것. 그 라벨은 기록 꼬리의 마지막 도구라, 새 말을 보낸 뒤 첫 도구가
  /// 돌기 전까지는 앞 턴의 일이다.
  String? get busyContext {
    // compact 는 도구 라벨보다 먼저 — 그동안 학생은 답을 못 하니 「무엇을 하던 중」
    // 보다 「지금 압축 중」이 사람이 알아야 할 말이다.
    if (isCompacting) {
      final pct = compactPct;
      return pct == null ? '컴팩트' : '컴팩트 $pct%';
    }
    if (background.isNotEmpty) {
      final n = background.length;
      return n == 1
          ? '백그라운드 · ${background.first}'
          : '백그라운드 $n개 · ${background.first}';
    }
    if (subagents.isNotEmpty) {
      return '서브에이전트 ${subagents.length} · ${subagents.first}';
    }
    return null;
  }

  /// 사람 손이 필요한가 — 승인·질문뿐이다. 데스크톱 `MachinesColRow::needs_you` 와 같은 규칙이라
  /// 방치(`idle`)·종류 모를 기다림은 쉬는 것과 같다. 폰만 그걸 주황 「오래 기다림」으로 띄워
  /// 데스크톱 「쉬는 중」과 어긋났다(2026-10-01 지적).
  bool get needsYou =>
      !closed &&
      const {'waiting', 'attention', 'blocked'}.contains(status) &&
      (kind == 'permission' || kind == 'question');

  /// 사람에게 묻는 말 한 줄. 묻지 않으면 null.
  String? get ask {
    if (!needsYou) return null;
    final line = (waitingFor ?? '').split('\n').map((l) => l.trim()).where((l) => l.isNotEmpty).firstOrNull;
    return line ?? (kind == 'permission' ? '승인 대기' : '답 기다림');
  }

  /// 도는 중 — 데스크톱 사이드바 다른 기기 줄과 같은 낱말 둘. `unknown`·빈 상태(셸)는 쉬는 것이다.
  bool get isBusy => status == 'working' || isCompacting;
  bool get isCompacting => status == 'compacting';

  /// 오류로 멈춘 턴 — 사람이 손대기 전엔 다시 돌지 않는다. 기다림·도는 중이 먼저다.
  bool get isStalled => !closed && !offline && !needsYou && !isBusy && error != null;

  /// 상태 낱말 — 판정은 [needsYou]·[isBusy] 로 데스크톱과 같고, 같은 학생이 두 화면에서 같은 말을 한다.
  String get statusWord {
    if (closed) return '닫힘';
    if (offline) return '끊김';
    if (needsYou) return kind == 'permission' ? '승인' : '질문';
    if (isBusy) return '하는 중';
    if (isStalled) return '멈춤';
    return '쉬는 중';
  }
  bool get isWebShell => id.startsWith('web-');

  /// Character assignment is optional, so the live harness also identifies an agent.
  bool get isShell => name.isEmpty && (harness?.isEmpty ?? true);
  String get displayName => name.isNotEmpty ? name : switch (harness) {
    'codex' => 'Codex',
    'claude' => 'Claude',
    null || '' => '셸',
    final value => value,
  };
  /// 목록 한 줄의 글 — 세션 이름. 학생 이름은 얼굴이 말한다(2026-10-01 「캐릭터 이름 빼고 …
  /// 세션 이름이랑 시간만」, 데스크톱 사이드바 목록 줄과 같다). 이름을 안 붙인 학생은 하네스
  /// 이름, 셸은 폴더.
  String get rowTitle {
    final s = session ?? '';
    if (s.isNotEmpty) return s;
    if (isShell) return subtitle.isNotEmpty ? subtitle : '셸';
    return harness == 'codex' ? 'Codex' : 'Claude';
  }

  /// 미니맵 칸의 글 — 데스크톱 배치도 칸(`sidebar_pulse::row_title`)과 같은 창 이름. 학생
  /// 이름을 달면 얼굴과 같은 말을 두 번 해 「무슨 일 하는 칸」인지가 지도에서 사라진다.
  /// 창 이름이 비면 목록 줄 글로 물러선다.
  String get mapTitle {
    final t = title.replaceFirst(_activityLead, '').trim();
    return t.isNotEmpty ? t : rowTitle;
  }

  /// 창 이름 앞의 도는 표시(`◐ `·`✳ `·`⠂ `) — 데스크톱 `plain_title` 과 같이 글자·숫자·여는
  /// 괄호·따옴표가 나올 때까지 뗀다. 서버가 떼는 것보다 넓다(반달 `◐` 는 서버를 지나온다).
  static final _activityLead = RegExp(r'''^[^\p{L}\p{N}\[(「"']+''', unicode: true);

  String get subtitle {
    // 목록엔 /rename 으로 붙인 이름(session)만 — 에이전트가 제 대화를 요약한 제목은
    // 안 보인다(2026-09-08 지시). 이름 없는 셸만 어느 폴더인지 한 마디.
    if (!isShell) return '';
    final parts = cwd.split('/').where((s) => s.isNotEmpty).toList();
    return parts.isEmpty ? '' : parts.last;
  }

  static Pane fromJson(Map<String, Object?> j, {String? machine}) => Pane(
    id: j['id'] as String? ?? '',
    name: j['name'] as String? ?? '',
    title: j['title'] as String? ?? '',
    status: j['status'] as String? ?? '',
    window: (j['window'] as num?)?.toInt() ?? 0,
    cwd: j['cwd'] as String? ?? '',
    slug: j['slug'] as String?,
    userName: j['user_name'] as String?,
    color: j['color'] as String?,
    model: j['model'] as String?,
    effort: j['effort'] as String?,
    machine: machine,
    kind: j['kind'] as String?,
    waitingFor: j['waiting_for'] as String?,
    waitingSecs: (j['waiting_secs'] as num?)?.toInt(),
    error: switch ((j['error'] as String?)?.trim()) {
      final String text when text.isNotEmpty => text,
      _ => null,
    },
    idleSecs: (j['idle_secs'] as num?)?.toInt(),
    reportedFailure: j['done_outcome'] == 'failed',
    doneUntilMs: switch (j['response_end']) {
      {'done_until_ms': final int until} => until,
      {'continues': true} || {'error': true} => 0,
      _ => j['done_outcome'] == 'succeeded' && j['done_at_ms'] is num
          ? (j['done_at_ms'] as num).toInt() + 6000 : null,
    },
    busySecs: (j['busy_secs'] as num?)?.toInt(),
    closed: j['closed'] == true,
    undocked: j['undocked'] == true,
    session: j['session'] as String?,
    harness: j['harness'] as String?,
    surfaceKey: j['surface_key'] as String?,
    agentSessionId: switch (j['response_end']) {
      {'session_id': final String id} => id,
      _ => null,
    },
    notificationId: j['notification_id'] as int?,
    mirrorOf: j['mirror_of'] as String?,
    contextPct: (j['context_pct'] as num?)?.toInt(),
    compactPct: (j['compact_pct'] as num?)?.toInt(),
    branch: j['branch'] as String?,
    modelLabel: j['model_label'] as String?,
    effortLabel: j['effort_label'] as String?,
    doing: j['doing'] as String?,
    background: [for (final s in (j['background'] as List?) ?? const []) '$s'],
    subagents: [for (final s in (j['subagents'] as List?) ?? const []) '$s'],
  );
  /// [fromJson] 이 읽는 꼴 그대로 — 허브 스냅숏이 디스크에 남긴다(`hub_snapshot.dart`).
  Map<String, Object?> toJson() => {
    'id': id,
    'name': name,
    'title': title,
    'status': status,
    'window': window,
    'cwd': cwd,
    'slug': ?slug,
    'color': ?color,
    'model': ?model,
    'effort': ?effort,
    'machine': ?machine,
    'kind': ?kind,
    'waiting_for': ?waitingFor,
    'error': ?error,
    if (closed) 'closed': true,
    if (undocked) 'undocked': true,
    'session': ?session,
    'harness': ?harness,
    'surface_key': ?surfaceKey,
    if (agentSessionId != null) 'response_end': {'session_id': agentSessionId},
    'mirror_of': ?mirrorOf,
    'branch': ?branch,
    'model_label': ?modelLabel,
    'effort_label': ?effortLabel,
  };

  /// 끊긴 기기에서 마지막으로 본 모습 — 이름·자리·얼굴은 두고 지금 일어나는 일(상태·도는 시간·하위 작업)은 뺀다.
  /// 지난 「하는 중」·「승인」을 지금 일처럼 보이면 누를 수 없는 것을 부르는 꼴이 된다.
  Pane get frozen => Pane(
    id: id,
    name: name,
    title: title,
    status: offlineStatus,
    window: window,
    cwd: cwd,
    slug: slug,
    color: color,
    model: model,
    effort: effort,
    machine: machine,
    closed: closed,
    undocked: undocked,
    session: session,
    harness: harness,
    surfaceKey: surfaceKey,
    agentSessionId: agentSessionId,
    mirrorOf: mirrorOf,
    branch: branch,
    modelLabel: modelLabel,
    effortLabel: effortLabel,
  );

  static const offlineStatus = 'offline';
  bool get offline => status == offlineStatus;
}

/// 데스크톱 창 안에서 pane 이 차지하는 자리 — 창 대비 백분율.
class PaneRect {
  const PaneRect({
    required this.surface,
    required this.x,
    required this.y,
    required this.w,
    required this.h,
    this.tabs = const [],
    this.tabActive,
  });

  final String surface;
  final int x;
  final int y;
  final int w;
  final int h;

  /// 이 자리에 앉은 탭들의 pane id(순서대로). 탭이 둘 이상일 때만 온다 — 탭 하나는
  /// 곧 `surface` 라 따로 싣지 않는다.
  final List<String> tabs;

  /// `tabs` 중 지금 앞에 나온 탭의 자리.
  final int? tabActive;

  /// 이 자리에 앉은 칸 모두와 지금 앞에 나온 칸.
  List<String> get seated => tabs.isEmpty ? [surface] : tabs;
  String get front => tabActive != null && tabActive! >= 0 && tabActive! < tabs.length ? tabs[tabActive!] : surface;

  Map<String, Object?> toJson() => {
    'surface_id': surface,
    'x': x,
    'y': y,
    'w': w,
    'h': h,
    if (tabs.isNotEmpty) 'tabs': tabs,
    'tab_active': ?tabActive,
  };

  static PaneRect? fromJson(Map<String, Object?> j) {
    final id = j['surface_id'] as String?;
    if (id == null) return null;
    int n(String k) => (j[k] as num?)?.toInt() ?? 0;
    final tabs = j['tabs'];
    return PaneRect(
      surface: id,
      x: n('x'),
      y: n('y'),
      w: n('w'),
      h: n('h'),
      tabs: tabs is List ? tabs.whereType<String>().toList() : const [],
      tabActive: (j['tab_active'] as num?)?.toInt(),
    );
  }
}

/// 방(윈도우) 하나의 배치 — 미니맵 재료. `idx` 가 pane 의 `window` 와 맞는다.
class WindowLayout {
  const WindowLayout({
    required this.idx,
    required this.active,
    required this.rects,
    this.aspect,
    this.name = '',
    this.cwd = '',
  });

  final int idx;
  final bool active;
  final List<PaneRect> rects;

  /// 데스크톱 pane 영역의 가로÷세로. 없으면(옛 서버) 흔한 창 모양으로 그린다.
  final double? aspect;

  /// 데스크톱 사이드바의 방 이름과 작업 폴더. 옛 서버는 비워 보낸다.
  final String name;
  final String cwd;

  /// 방 머리 글 — `/sessions` 라벨과 같은 「이름 · 폴더」 꼴. 이름이 없으면 빈 글.
  String get title => name.isEmpty
      ? ''
      : cwd.isEmpty
      ? name
      : '$name · $cwd';

  Map<String, Object?> toJson() => {
    'idx': idx,
    if (active) 'active': true,
    'aspect': ?aspect,
    if (name.isNotEmpty) 'name': name,
    if (cwd.isNotEmpty) 'cwd': cwd,
    'panes': [for (final r in rects) r.toJson()],
  };

  static WindowLayout fromJson(Map<String, Object?> j) {
    final panes = j['panes'];
    final a = (j['aspect'] as num?)?.toDouble();
    return WindowLayout(
      idx: (j['idx'] as num?)?.toInt() ?? 0,
      active: j['active'] == true,
      aspect: a != null && a > 0 ? a : null,
      name: j['name'] as String? ?? '',
      cwd: j['cwd'] as String? ?? '',
      rects: [
        if (panes is List)
          for (final p in panes)
            if (p is Map) ?PaneRect.fromJson(p.cast<String, Object?>()),
      ],
    );
  }
}

class Machine {
  const Machine({
    required this.label,
    String? route,
    required this.online,
    required this.panes,
    this.agoSecs,
    this.rttMs,
  }) : route = route ?? label;
  final String label;

  /// HTTP/WS `m/<route>/`에 쓸 안정 식별자. 옛 응답은 표시 이름으로 폴백한다.
  final String route;
  final bool online;
  final List<Pane> panes;

  /// 마지막으로 닿은 지 몇 초 — 옛 서버는 안 준다.
  final int? agoSecs;
  final int? rttMs;
}

/// 기준 기기의 명부([hub])에 관문이 아는 계정 기기([live], `/relay/account-machines`)를 겹친다. 명부가 그 기기를
/// 모르거나 「연결 안 됨」으로 내보내도 관문에 붙어 있으면 `~id` 로 닿는다 — 학생은 그 경로로 따로 읽는다.
/// 기준 기기 자신은 빠진다(첫 칸으로 이미 보인다).
List<Machine> withAccountMachines(List<Machine> hub, Object? live) {
  final list = live is Map ? live['machines'] : null;
  if (list is! List) return hub;
  final out = [...hub];
  for (final m in list) {
    if (m is! Map) continue;
    final (id, name, aliases) = (m['id'], m['machine'], m['aliases']);
    if (id is! String || id.isEmpty || id == (live as Map)['hub']) continue;
    final route = '~$id';
    final names = {
      if (name is String) name,
      if (aliases is List) ...aliases.whereType<String>(),
    };
    final i = out.indexWhere((x) => x.route == route || names.contains(x.label) || names.contains(x.route));
    if (i >= 0 && out[i].online) continue;
    final entry = Machine(
      label: i >= 0 ? out[i].label : (name is String && name.isNotEmpty ? name : id),
      route: route,
      online: true,
      panes: const [],
    );
    if (i >= 0) {
      out[i] = entry;
    } else {
      out.add(entry);
    }
  }
  return out;
}

/// `/term/changes` 한 번의 답.
class Changes {
  const Changes({required this.epoch, required this.status});

  /// 서버 롱폴 상한(15초)과 같다 — 더 달라 해도 서버가 자른다.
  static const longPollSecs = 15;

  final int epoch;

  /// 학생 상태 전이에도 번호가 오른다 — 거짓이면 배치 변화만이라 상태는 폴링으로 본다.
  final bool status;
}

class Me {
  const Me({required this.name, required this.owner, this.machine});
  final String name;
  final bool owner;
  final String? machine;
}

/// 데스크톱이 지금 쓰는 색(`GET design-tokens`). 격자를 그 화면과 같은 색으로 그린다 —
/// 폰만 다른 팔레트면 같은 학생 화면이 다른 물건처럼 보인다.
class DesignTokens {
  const DesignTokens({
    required this.dark,
    required this.bg,
    required this.fg,
    required this.accent,
    required this.ansi,
    required this.surface,
    required this.surfaceHover,
    required this.border,
    required this.text,
    required this.textDim,
    required this.onAccent,
    required this.danger,
    this.characterAccents = const {},
    this.minContrast = defaultMinContrast,
  });

  /// 데스크톱 설정 화면의 「Default」 프리셋 — 옛 서버는 값을 안 보낸다.
  static const defaultMinContrast = 2.5;

  DesignTokens withMinContrast(double v) => DesignTokens(
    dark: dark,
    bg: bg,
    fg: fg,
    accent: accent,
    ansi: ansi,
    surface: surface,
    surfaceHover: surfaceHover,
    border: border,
    text: text,
    textDim: textDim,
    onAccent: onAccent,
    danger: danger,
    characterAccents: characterAccents,
    minContrast: v,
  );

  final bool dark;
  final int bg;
  final int fg;
  final int accent;

  /// ANSI 0–15, ARGB.
  final List<int> ansi;

  /// 앱 화면(허브·상단 바·입력창)이 데스크톱과 같은 얼굴이 되도록 쓰는 색들.
  final int surface;
  final int surfaceHover;
  final int border;
  final int text;
  final int textDim;
  final int onAccent;
  final int danger;

  /// 학생 이름 → 그 학생의 색. pane 에 색이 없을 때 이름으로 찾는다.
  final Map<String, int> characterAccents;

  /// 셀이 스스로 고른 글자색(256색·트루컬러)을 바탕과 이 비율 이상 벌리는 바닥 —
  /// 데스크톱과 같은 값이어야 같은 화면이 같은 색으로 보인다.
  final double minContrast;

  /// `#rrggbb`·`#rrggbbaa` → 불투명 ARGB. 알파는 버린다 — 격자 배경은 늘 꽉 찬 색이다.
  static int? parseHex(Object? v) {
    if (v is! String) return null;
    final h = v.startsWith('#') ? v.substring(1) : v;
    if (h.length != 6 && h.length != 8) return null;
    final rgb = int.tryParse(h.substring(0, 6), radix: 16);
    return rgb == null ? null : 0xff000000 | rgb;
  }

  /// 알파가 있는 색을 [under] 위에 얹은 불투명한 색. 테두리는 반투명으로 오는데 알파를 버리면 밝은 회색 줄이 된다.
  static int? _over(Object? v, int under) {
    final rgb = parseHex(v);
    final h = v is String ? v.replaceFirst('#', '') : '';
    final alpha = h.length == 8 ? int.tryParse(h.substring(6), radix: 16) : 255;
    if (rgb == null || alpha == null) return rgb;
    int mix(int shift) => (((rgb >> shift) & 255) * alpha + ((under >> shift) & 255) * (255 - alpha)) ~/ 255;
    return 0xff000000 | mix(16) << 16 | mix(8) << 8 | mix(0);
  }

  static DesignTokens? fromJson(Object? json) {
    if (json is! Map) return null;
    final palette = json['palette'];
    if (palette is! Map) return null;
    final bg = parseHex(palette['bg']);
    final fg = parseHex(palette['fg']);
    final ansiRaw = json['ansi'];
    if (bg == null || fg == null || ansiRaw is! List || ansiRaw.length < 16) {
      return null;
    }
    final accent = parseHex(palette['accent']) ?? fg;
    final ansi = <int>[];
    for (final c in ansiRaw.take(16)) {
      final v = parseHex(c);
      if (v == null) return null;
      ansi.add(v);
    }
    final dark = json['theme'] != 'light';
    final text = parseHex(palette['text']) ?? fg;
    final accentsRaw = json['character_accents'];
    final accents = <String, int>{
      if (accentsRaw is Map)
        for (final e in accentsRaw.entries)
          if (e.key is String && parseHex(e.value) != null)
            e.key as String: parseHex(e.value)!,
    };
    return DesignTokens(
      dark: dark,
      bg: bg,
      fg: fg,
      accent: accent,
      ansi: ansi,
      surface: parseHex(palette['surface']) ?? bg,
      surfaceHover:
          parseHex(palette['surface_hover']) ??
          parseHex(palette['surface']) ??
          bg,
      border: _over(palette['border'], bg) ?? text,
      text: text,
      textDim: parseHex(palette['text_dim']) ?? text,
      onAccent:
          parseHex(palette['on_accent']) ?? (dark ? 0xff000000 : 0xffffffff),
      danger: parseHex(palette['danger']) ?? 0xffe0584e,
      characterAccents: accents,
      minContrast: switch (json['min_contrast']) {
        final num v => v.toDouble(),
        _ => defaultMinContrast,
      },
    );
  }

  /// [fromJson] 이 다시 읽는 모양.
  Map<String, Object?> toJson() {
    String hex(int c) => '#${(c & 0xffffff).toRadixString(16).padLeft(6, '0')}';
    return {
      'theme': dark ? 'dark' : 'light',
      'palette': {
        'bg': hex(bg),
        'fg': hex(fg),
        'accent': hex(accent),
        'surface': hex(surface),
        'surface_hover': hex(surfaceHover),
        'border': hex(border),
        'text': hex(text),
        'text_dim': hex(textDim),
        'on_accent': hex(onAccent),
        'danger': hex(danger),
      },
      'ansi': [for (final c in ansi) hex(c)],
      'character_accents': {for (final e in characterAccents.entries) e.key: hex(e.value)},
      'min_contrast': minContrast,
    };
  }
}

/// 서버 하나. 주소 뒤 `/` 까지가 루트라 모든 경로는 상대로 붙는다 — `/u/<slug>/`
/// 아래에서는 slug 가 자격이고, 그 자격은 상대경로에 저절로 따라간다.
class Server {
  Server(Uri root, {http.Client? client, this.share})
    : root = normalize(root),
      account = null {
    _client = OriginClient(this.root, client: client);
  }

  Server.account(AccountSession session, {http.Client? client, KasanetNative? kasanet, bool connectDirect = true})
    : root = session.root, account = session, share = null {
    final native = connectDirect ? (kasanet ?? startKasanet()) : null;
    _kasanet = native == null ? null : KasanetRouter(native, _KasanetGateway(this));
    _client = OriginClient(session.origin, client: client, token: session.token,
      onUnauthorized: () => onUnauthorized?.call(),
      direct: isDirect, fallback: _gatewayOf);
  }

  /// 데스크톱 직통(카사넷) 길 고르기. 계정 연결에서만 — 옛 주소(`/u/<slug>/`)는 관문 그대로.
  KasanetRouter? _kasanet;

  /// 어느 기계의 길이 직통↔관문으로 바뀌면 깨운다. 오래 붙는 소켓이 새 길로 다시 붙을 때 쓴다.
  Listenable? get routeChanges => _kasanet;

  /// 이 주소가 앱 안 카사넷 입구(데스크톱 직통)로 가는가.
  bool isDirect(Uri u) => _kasanet?.owns(u) ?? false;

  /// 앱이 뒤에 있다 돌아왔다 — 그 사이 끊겼을 묶어 둔 연결을 버린다(`main.dart` 복귀).
  void freshConnections() => _client.freshConnections();

  /// 앱을 다시 켜도 같은 연결인지 가리는 값(`resume_spot.dart`) — 계정이면 관문과 계정, 옛 주소면 그 주소.
  String get resumeScope => switch (account) {
    final a? => '${a.origin}|${a.account}',
    null => root.toString(),
  };

  /// (직통인가, 왕복 ms). 아직 모르는 기계·옛 주소면 null.
  (bool, int?)? pathOf(String? machine) => _kasanet?.pathOf(machine);

  /// 입구 길이 직통이 아니라 국내 자체 중계인가.
  bool relayedOf(String? machine) => _kasanet?.relayedOf(machine) ?? false;

  /// 입구 길이 본진을 거치는가.
  bool viaHomeOf(String? machine) => _kasanet?.viaHomeOf(machine) ?? false;

  /// 입구로 가는 길의 이름.
  String wayOf(String? machine) => viaHomeOf(machine) ? '본진 거침' : relayedOf(machine) ? '국내 중계' : '직통';

  /// 그 기계가 스스로 잰 본진 될 만함(`/version` 의 `kasanet.home`). 닿지 않거나 옛 버전이면 null.
  Future<HomeFit?> homeFit(String machine) async {
    final res = await _client.get(uri('version', machine: machine)).timeout(const Duration(seconds: 10));
    if (res.statusCode != 200) return null;
    final body = jsonDecode(utf8.decode(res.bodyBytes));
    final node = body is Map ? body['kasanet'] : null;
    return HomeFit.fromJson(node is Map ? node['home'] : null);
  }

  /// 관문이 확인해 주는 값(`machines` 의 살아 있는 기계 목록)과 카사넷 자체를 배우는 길은 늘 관문으로.
  static bool _gatewayOnly(String path) =>
      path == 'machines' || path == 'version' || path.startsWith('kasanet/');

  Uri? _gatewayOf(Uri u) {
    final machine = _kasanet?.machineOf(u);
    if (machine == null) return null;
    final g = _gatewayUri(u.path.replaceFirst('/', ''), machine: machine.isEmpty ? null : machine);
    return u.hasQuery ? g.replace(query: u.query) : g;
  }

  final Uri root;
  final AccountSession? account;

  /// 링크로 연 연결이면 컴퓨터가 허락한 것. 앱으로 붙었으면 없다.
  final ShareAccess? share;
  late final OriginClient _client;
  final Set<void Function()> _closeListeners = {};
  void Function()? onUnauthorized;
  bool get isClosed => _closed;
  bool _closed = false;
  List<String>? get wsProtocols => account?.protocols;
  void addCloseListener(void Function() listener) => _closeListeners.add(listener);
  void removeCloseListener(void Function() listener) => _closeListeners.remove(listener);

  static Uri normalize(Uri u) =>
      u.path.endsWith('/') ? u : u.replace(path: '${u.path}/');

  /// 사람이 붙여 넣은 글을 주소로. 스킴이 없으면 https, 쿼리·조각은 버린다.
  static Uri? parse(String text) {
    var t = text.trim();
    if (t.isEmpty) return null;
    if (!t.contains('://')) t = 'https://$t';
    final u = Uri.tryParse(t);
    if (u == null || u.host.isEmpty || u.userInfo.isNotEmpty ||
        !const ['http', 'https'].contains(u.scheme)) {
      return null;
    }
    return normalize(
      Uri(
        scheme: u.scheme,
        host: u.host,
        port: u.hasPort ? u.port : null,
        path: u.path.isEmpty ? '/' : u.path,
      ),
    );
  }

  static String _prefix(String? machine) =>
      machine == null ? '' : 'm/${Uri.encodeComponent(machine)}/';

  /// `%N` 같은 pane id 는 문자열로 붙이지 않는다 — queryParameters 가 `%25N` 으로
  /// 인코딩해야 서버가 제 id 로 읽는다.
  ///
  /// 그 기계가 직통이면 앱 안 카사넷 입구로, 아니면 관문으로 — 요청마다 이 순간의 길을 고른다.
  Uri uri(String path, {Map<String, String>? query, String? machine}) {
    final direct = _gatewayOnly(path) ? null : _kasanet?.base(machine);
    if (direct != null) {
      final u = direct.resolve(path);
      if (!isDirect(u)) throw const ServerException('연결 범위를 벗어난 주소예요.');
      return query == null ? u : u.replace(queryParameters: query);
    }
    return _gatewayUri(path, query: query, machine: machine);
  }

  Uri _gatewayUri(String path, {Map<String, String>? query, String? machine}) {
    final u = root.resolve('${_prefix(machine)}$path');
    if (!sameOrigin(root, u) || !u.path.startsWith(root.path)) {
      throw const ServerException('연결 범위를 벗어난 주소예요.');
    }
    return query == null ? u : u.replace(queryParameters: query);
  }

  /// 원본 기기의 홈 폴더 — `~/` 로 시작하는 길은 원본만 푼다.
  Future<String> homeDir({String? machine}) async {
    final home = await _getJson(
      'term/path',
      query: {'path': '/'},
      machine: machine,
      timeout: const Duration(seconds: 15),
    );
    if (home is! Map || home['home'] is! String || (home['home'] as String).isEmpty) {
      throw const ServerException('원본 기기의 홈 폴더를 찾지 못했어요');
    }
    return home['home'] as String;
  }

  Future<Uint8List> resultFileBytes(String path, {String? machine}) async {
    if (path.startsWith('~/')) {
      path = '${await homeDir(machine: machine)}/${path.substring(2)}';
    }
    final http.Response response;
    try {
      response = await _client
          .get(uri('term/file', query: {'path': path}, machine: machine))
          .timeout(const Duration(seconds: 30));
    } catch (_) {
      throw const ServerException('원본 기기에서 파일을 받지 못했어요');
    }
    if (response.statusCode == 413) {
      throw const ServerException('32MB를 넘는 파일은 원본 기기에서 열어 주세요');
    }
    if (response.statusCode == 404) {
      throw const ServerException('그 파일을 찾을 수 없어요');
    }
    if (response.statusCode != 200) {
      throw ServerException('파일을 받지 못했어요', status: response.statusCode);
    }
    if (response.bodyBytes.length > 32 * 1024 * 1024) {
      throw const ServerException('파일이 너무 커요');
    }
    return response.bodyBytes;
  }

  Future<Uint8List> imageBytes(Uri uri) async => (await _image(uri)).bodyBytes;

  Future<http.Response> _image(Uri uri) async {
    if (!isDirect(uri) && (!sameOrigin(root, uri) || !uri.path.startsWith(root.path))) {
      throw const ServerException('이미지 주소를 확인하지 못했어요.');
    }
    try {
      final response = await _client.get(uri).timeout(const Duration(seconds: 15));
      if (response.statusCode != 200) {
        throw ServerException('이미지를 불러오지 못했어요.', status: response.statusCode);
      }
      return response;
    } on ServerException {
      rethrow;
    } catch (_) {
      throw const ServerException('이미지를 불러오지 못했어요.');
    }
  }

  /// 일하는 학생의 걷는 그림 — 데스크톱 사이드바가 그리는 프레임을 가로로 이은 PNG 와 그 프레임 수·간격.
  /// 수·간격을 헤더로 받는 것은 PC 상수를 폰이 따로 들지 않으려는 것이다. 길이 없는 옛 서버(404)·외형을 끈
  /// 데스크톱·헤더가 깨진 답은 null — 부르는 쪽은 얼굴로 선다.
  Future<({Uint8List png, int frames, int frameMs})?> walkSheet(String slug, {String? machine, String motion = 'walk'}) async {
    final http.Response res;
    try {
      res = await _image(walk(slug, machine: machine, motion: motion));
    } on ServerException {
      return null;
    }
    final frames = int.tryParse(res.headers['x-kasa-walk-frames'] ?? '') ?? 0;
    final frameMs = int.tryParse(res.headers['x-kasa-walk-ms'] ?? '') ?? 0;
    if (frames < 1 || frameMs < 1) return null;
    return (png: res.bodyBytes, frames: frames, frameMs: frameMs);
  }

  /// 대화에 박힌 소리·영상(`[[km:…]]`)의 정보 JSON. 블록을 낸 기기에만 묻는다 — 다른 기기의 같은 id 는
  /// 남의 것이다.
  Future<Object?> inlineMediaInfo(String id, {String? machine}) async {
    final res = await _inlineMedia(
      uri('term/inline-media', query: {'id': id}, machine: machine),
      const Duration(seconds: 15),
    );
    try {
      return jsonDecode(utf8.decode(res.bodyBytes));
    } catch (_) {
      throw const ServerException('미디어 정보를 읽지 못했어요');
    }
  }

  Future<Uint8List> inlineMediaPoster(String id, {String? machine}) async =>
      (await _inlineMedia(
        uri('term/inline-media/poster', query: {'id': id}, machine: machine),
        const Duration(seconds: 15),
      )).bodyBytes;

  /// PDF 카드의 [n](1부터) 쪽 PNG — PC 가 그려 준다. 폰은 PDF 를 풀지 않는다.
  Future<Uint8List> inlineMediaPage(String id, int n, {String? machine}) async =>
      (await _inlineMedia(
        uri('term/inline-media/page', query: {'id': id, 'n': '$n'}, machine: machine),
        const Duration(seconds: 30),
      )).bodyBytes;

  /// 파일의 [offset] 부터 [length] 바이트. 한 번에 다 받지 않고 조각으로 — 큰 영상을 메모리에 통째로
  /// 올리지 않는다. [abort] 가 끝나면 받던 요청을 끊는다(카드의 「취소」).
  Future<Uint8List> inlineMediaChunk(
    String id, {
    required int offset,
    required int length,
    String? machine,
    Future<void>? abort,
  }) async {
    final res = await _inlineMedia(
      uri(
        'term/inline-media/file',
        query: {'id': id, 'offset': '$offset', 'len': '$length'},
        machine: machine,
      ),
      const Duration(seconds: 60),
      abort: abort,
    );
    if (res.bodyBytes.length != length) {
      throw const ServerException('받은 조각의 크기가 맞지 않아요');
    }
    return res.bodyBytes;
  }

  Future<http.Response> _inlineMedia(
    Uri u,
    Duration timeout, {
    Future<void>? abort,
  }) async {
    if (!isDirect(u) &&
        (!sameOrigin(root, u) || !u.path.startsWith(root.path))) {
      throw const ServerException('미디어 주소를 확인하지 못했어요');
    }
    // 계정 연결은 본문까지 send 안에서 다 읽는다 — 시간 상한도 취소와 같은 끊기로 걸어야 요청이 실제로 멈춘다.
    final stop = Completer<void>();
    var timedOut = false;
    abort?.whenComplete(() {
      if (!stop.isCompleted) stop.complete();
    });
    final timer = Timer(timeout, () {
      timedOut = true;
      if (!stop.isCompleted) stop.complete();
    });
    final http.Response res;
    try {
      final req = http.AbortableRequest('GET', u, abortTrigger: stop.future);
      res = await http.Response.fromStream(await _client.send(req));
    } on http.RequestAbortedException {
      if (timedOut) throw const ServerException('원본 기기가 답하지 않아요');
      rethrow;
    } catch (_) {
      throw const ServerException('원본 기기에 닿지 못했어요');
    } finally {
      timer.cancel();
    }
    return switch (res.statusCode) {
      200 => res,
      404 => throw const ServerException('원본 기기에 이 미디어가 없어요', status: 404),
      403 => throw const ServerException('이 미디어를 볼 권한이 없어요', status: 403),
      400 => throw const ServerException('미디어 요청이 잘못됐어요', status: 400),
      final s => throw ServerException('미디어를 받지 못했어요 (HTTP $s)', status: s),
    };
  }

  Uri wsUri(
    String path, {
    required Map<String, String> query,
    String? machine,
    bool gateway = false,
  }) {
    final u = gateway
        ? _gatewayUri(path, query: query, machine: machine)
        : uri(path, query: query, machine: machine);
    return u.replace(scheme: u.scheme == 'https' ? 'wss' : 'ws');
  }

  /// 소켓 인증 부프로토콜 — 관문 소켓에만. 카사넷 입구에는 자격을 싣지 않는다.
  List<String>? wsProtocolsFor(Uri u) =>
      isDirect(u.replace(scheme: u.scheme == 'wss' ? 'https' : 'http')) ? null : wsProtocols;

  /// 소켓 악수가 HTTP 로 거절됐을 때 사람에게 보일 까닭. 소켓 라이브러리는 상태도 본문도 넘겨주지 않아 같은 주소를
  /// 한 번 GET 한다 — 관문의 거절은 업그레이드 전에 나므로 같은 답이 온다. 닿지 못했거나 거절이 아니면 null.
  Future<String?> socketRefusal(Uri ws) async {
    final http.Response res;
    try {
      res = await _client
          .get(ws.replace(scheme: ws.scheme == 'wss' ? 'https' : 'http'))
          .timeout(const Duration(seconds: 10));
    } catch (_) {
      return null;
    }
    Object? error;
    try {
      final j = jsonDecode(utf8.decode(res.bodyBytes));
      if (j is Map) error = j['error'];
    } catch (_) {}
    return switch ((res.statusCode, error)) {
      (_, 'account_device_unavailable') =>
        '이 기계는 지금 로그인한 계정으로 닿지 않아요. 그 기계가 꺼져 있거나 같은 계정으로 로그인돼 있지 않아요.',
      (401, _) => '로그인이 만료되어 화면을 열 수 없어요. 다시 로그인해 주세요.',
      (404, _) => '그 기계의 카사텀이 관문에 붙어 있지 않아요.',
      (final s, _) when s == 502 || s == 503 || s == 504 => '관문이 그 기계로 길을 열지 못했어요 (HTTP $s).',
      _ => null,
    };
  }

  /// 오류 문구·설정 화면용. slug 는 자격이라 가린다.
  String describe() {
    final p = root.path;
    final shown = p.startsWith('/u/') ? '/u/•••/' : p;
    final port = root.hasPort ? ':${root.port}' : '';
    return '${root.host}$port$shown';
  }

  Future<Object?> _getJson(
    String path, {
    Map<String, String>? query,
    String? machine,
    Duration? timeout,
  }) async {
    final http.Response res;
    try {
      final req = _client.get(uri(path, query: query, machine: machine));
      res = await (timeout == null ? req : req.timeout(timeout));
    } catch (_) {
      throw ServerException('${describe()} 에 닿지 못했다');
    }
    if (res.statusCode != 200) {
      throw ServerException(
        '${describe()} 응답 ${res.statusCode} ($path)',
        status: res.statusCode,
      );
    }
    try {
      final bytes = res.bodyBytes;
      return bytes.length < _decodeAsideFrom ? _decodeJson(bytes) : await compute(_decodeJson, bytes);
    } catch (_) {
      throw ServerException('${describe()} 응답을 읽지 못했다 ($path)');
    }
  }

  /// 앞 대화 한 쪽(1~2MB)을 화면 스레드에서 풀면 그동안 굴리던 목록이 멎는다 — 큰 답은 따로 푼다.
  static const _decodeAsideFrom = 256 << 10;

  static Object? _decodeJson(Uint8List bytes) => jsonDecode(utf8.decode(bytes));

  /// 색은 장식이라 실패해도 화면을 막지 않는다 — 못 받으면 null, 앱 기본색으로 간다.
  Future<DesignTokens?> designTokens({String? machine}) async {
    final Object? raw;
    try {
      raw = await _getJson('design-tokens', machine: machine);
    } on ServerException {
      return null;
    }
    final t = DesignTokens.fromJson(raw);
    if (t == null || (raw is Map && raw['min_contrast'] is num)) return t;
    // 옛 데스크톱은 토큰에 대비 바닥을 안 싣는다 — 설정 화면이 읽는 값에서 같은 것을 꺼낸다.
    // 그것도 없으면 프리셋 기본값으로 간다(색 하나 때문에 화면을 막지 않는다).
    try {
      final v = await _getJson('settings/values', machine: machine);
      if (v is Map && v['appearance'] is Map) {
        final m = (v['appearance'] as Map)['min_contrast'];
        if (m is num) return t.withMinContrast(m.toDouble());
      }
    } on ServerException {
      // 무시 — 기본값으로.
    }
    return t;
  }

  /// 데스크톱 설정 화면의 「외형」 값 그대로 — 테마·강조색·모서리 목록과 지금 고른 것.
  /// 폰이 그 화면을 흉내 내지 않고 같은 목록을 받아 같은 액션을 보낸다.
  Future<Map<String, Object?>?> appearance({String? machine}) async {
    final v = await _getJson('settings/values', machine: machine);
    if (v is! Map) return null;
    final a = v['appearance'];
    return a is Map ? a.cast<String, Object?>() : null;
  }

  /// 하단바 「브라우저 기기」와 같은 목록 — 고른 기계·후보·이 기계 이름·폰 여부.
  Future<BrowserTarget?> browserTarget({String? machine}) async {
    final v = await _getJson('settings/values', machine: machine);
    if (v is! Map) return null;
    final b = v['browser'];
    if (b is! Map) return null;
    return BrowserTarget(
      machine: b['machine'] as String? ?? '',
      candidates: [
        for (final c in (b['candidates'] as List?) ?? const []) '$c',
      ],
      local: b['local'] as String? ?? '',
      phone: b['phone'] == true,
    );
  }

  /// 데스크톱 설정 액션 — 이름·인자가 설정 화면의 웹 쪽과 같다(`theme-mode`·`accent`·
  /// `shape`…). 데스크톱이 그 자리에서 바뀌고 색이 폰으로 되돌아온다.
  Future<void> settingsAction(
    String action, {
    String? id,
    String? label,
    String? machine,
  }) async {
    await desktopAction('settings/action',
        body: {'action': action, 'id': ?id, 'label': ?label}, machine: machine);
  }

  Future<Map<String, dynamic>> desktopValues(String path, {
    String? machine, Map<String, String>? query,
  }) async {
    final value = await _getJson(path, machine: machine, query: query,
        timeout: const Duration(seconds: 20));
    if (value is! Map<String, dynamic>) {
      throw const ServerException('PC 응답을 읽지 못했어요.');
    }
    if (value['ok'] == false) {
      throw ServerException(value['error'] is String
          ? value['error'] as String : 'PC에서 요청을 처리하지 못했어요.');
    }
    return value;
  }

  Future<Map<String, dynamic>> desktopAction(String path, {
    String? machine, Map<String, String>? query, Object? body,
  }) async {
    final response = await _mutate(path, machine: machine, query: query, json: body);
    Object? value;
    try { value = jsonDecode(response.body); } catch (_) {}
    if (response.statusCode != 200 || value is! Map<String, dynamic> || value['ok'] != true) {
      throw ServerException(
        value is Map && value['error'] is String
            ? value['error'] as String : 'PC에서 요청을 처리하지 못했어요 (${response.statusCode}).',
        status: response.statusCode,
      );
    }
    return value;
  }

  /// 그 기기의 Claude 계정 칸 — 등록 슬롯과 지금 계정, 공통 선택을 못 따라간 사정.
  Future<ClaudeDeviceAccounts> claudeDeviceAccounts({
    String? machine,
    bool watching = false,
  }) async {
    final raw = await _getJson(
      'settings/values',
      machine: machine,
      query: watching ? const {'watch_accounts': '1'} : null,
      timeout: const Duration(seconds: 15),
    );
    try {
      return ClaudeDeviceAccounts.parse(raw);
    } on FormatException {
      throw const ServerException('이 기기의 KASA를 새 버전으로 업데이트해 주세요.', status: 404);
    }
  }

  Future<ClaudePhoneLogin> claudePhoneLogin({
    required String action,
    required String id,
    required String machineId,
    required String slotId,
    String? label,
    String? machine,
    Duration? timeout = const Duration(seconds: 20),
  }) async {
    if (isClosed) throw const ServerException('연결이 바뀌었어요. 계정 목록을 다시 열어 주세요.');
    if (!const {'start', 'status', 'code', 'cancel', 'confirm'}.contains(action) ||
        machineId.isEmpty || slotId.isEmpty || id.isEmpty ||
        (action == 'start' && (id != slotId || label == null || !claudeLoginNonce(label))) ||
        (machine != null && machine != '~$machineId')) {
      throw const ServerException('로그인할 기기와 계정을 확인하지 못했어요.');
    }
    if (action == 'code' && (label == null || !claudeLoginCode(label))) {
      throw ServerException(claudeLoginError('phone_login_invalid_code'), code: 'phone_login_invalid_code');
    }
    final http.Response response;
    try {
      final request = _client.post(
        uri('settings/action', machine: machine),
        headers: {'content-type': 'application/json'},
        body: jsonEncode({'action': 'claude-phone-login-$action', 'id': id,
          'label': ?(action == 'start' ? jsonEncode({'nonce': label, 'machine_id': machineId}) : label)}),
      );
      response = await (timeout == null ? request : request.timeout(timeout));
    } catch (_) {
      throw const ServerException('기기에 닿지 못했어요. 연결을 확인하고 다시 시도해 주세요.');
    }
    if (isClosed) throw const ServerException('연결이 바뀌었어요. 계정 목록을 다시 열어 주세요.');
    if (response.statusCode != 200) {
      throw ServerException(switch (response.statusCode) {
        400 || 404 || 405 => '이 기기의 KASA를 새 버전으로 업데이트해 주세요.',
        401 || 403 => '접근할 수 없어요. KASA 계정과 기기 연결을 확인해 주세요.',
        _ => '기기에 닿지 못했어요. 연결을 확인하고 다시 시도해 주세요.',
      }, status: response.statusCode);
    }
    try {
      final body = jsonDecode(utf8.decode(response.bodyBytes));
      if (body is! Map) throw const FormatException('phone_login_reply');
      if (body['ok'] != true) {
        final code = body['error_code'] is String ? body['error_code'] as String : null;
        throw ServerException(claudeLoginError(code), code: code);
      }
      final login = ClaudePhoneLogin.parse(body['phone_login']);
      if (login.machineId != machineId || login.slotId != slotId ||
          (action != 'start' && login.flowId != id)) {
        throw const ServerException('응답한 기기나 계정이 달라요. 목록을 새로 받아 주세요.');
      }
      return login;
    } on FormatException {
      throw const ServerException('로그인 응답을 확인하지 못했어요. 이 기기의 KASA를 업데이트해 주세요.');
    }
  }

  /// 기기 색·아이콘·이름 — 기준 기기가 지금 칠하는 색과 계정 설정의 아이콘·이름. 장식이라 못 받은 쪽은 비운다.
  Future<MachineLooks> machineLooks() async {
    Object? appearance;
    Object? icons;
    Object? names;
    Object? settings;
    String? rootId;
    await Future.wait([
      () async {
        rootId = await machineId();
      }(),
      () async {
        try {
          final v = await _getJson('settings/values', timeout: const Duration(seconds: 10));
          if (v is Map) appearance = v['appearance'];
        } on ServerException {
          // 이전 버전·끊김 — 이름 규칙으로 간다.
        }
      }(),
      () async {
        final a = account;
        if (a == null) return;
        try {
          // 옵트인 키들 — 이름을 대야 관문이 싣는다.
          final res = await _client
              .get(a.origin.resolve('/relay/account-sync'), headers: {'x-kasa-sync-keys': ['device_names', ...DeviceTint.keys].join(',')})
              .timeout(const Duration(seconds: 10));
          if (res.statusCode != 200) return;
          final j = jsonDecode(utf8.decode(res.bodyBytes));
          if (j is Map && j['settings'] is Map) {
            settings = j['settings'];
            icons = (j['settings'] as Map)['device_icons'];
            names = (j['settings'] as Map)['device_names'] ?? const <String, String>{};
          }
        } catch (_) {}
      }(),
    ]);
    return MachineLooks.parse(appearance: appearance, deviceIcons: icons, deviceNames: names, account: settings, rootId: rootId);
  }

  /// 기준 기기의 id(`/version` 의 `machine_id`). 이전 버전·끊김이면 null.
  Future<String?> machineId() async {
    try {
      final v = await _getJson('version', timeout: const Duration(seconds: 10));
      final id = v is Map ? v['machine_id'] : null;
      return id is String && id.isNotEmpty ? id : null;
    } on ServerException {
      return null;
    }
  }

  Future<Me> me() async {
    final j = await _getJson('mobile/me');
    if (j is! Map) throw ServerException('${describe()} 는 카사텀이 아닌 것 같다');
    return Me(
      name: j['name'] as String? ?? '',
      owner: j['owner'] == true,
      machine: j['machine'] as String?,
    );
  }

  Future<List<Pane>> panes({String? machine}) async {
    // The account hub can change while the phone is asleep. Resolve before reading
    // panes and carry that stable route with every row, including the default machine.
    if (account != null && machine == null) {
      final id = await machineId();
      if (id == null) {
        throw const ServerException('기기 정보를 확인하는 중이에요. 잠시 뒤 다시 연결해요.');
      }
      machine = '~$id';
    }
    final j = await _getJson('term/panes', machine: machine);
    return _panesFrom(j, machine: machine);
  }

  static List<Pane> _panesFrom(Object? j, {String? machine}) => [
    if (j is List)
      for (final e in j)
        if (e is Map)
          Pane.fromJson(e.cast<String, Object?>(), machine: machine),
  ];

  /// 방(window) 이름 — 인덱스가 pane 의 `window` 와 맞는다.
  Future<List<String>> sessions() async {
    final j = await _getJson('sessions');
    final labels = j is Map ? j['labels'] : null;
    return [
      if (labels is List)
        for (final l in labels) l is String ? l : '',
    ];
  }

  /// 방마다의 pane 배치. 서버가 못 주면(이전 버전) 빈 목록 — 허브는 목록만 그린다.
  Future<List<WindowLayout>> windows({String? machine}) async {
    final j = await _getJson('windows', machine: machine);
    final list = j is Map ? j['windows'] : null;
    return [
      if (list is List)
        for (final w in list)
          if (w is Map) WindowLayout.fromJson(w.cast<String, Object?>()),
    ];
  }

  /// 목록이 바뀌었나 — `since` 보다 새 번호가 나오거나 `wait` 초가 지나면 돌아온다.
  /// 서버가 번호를 올리는 때에 학생 상태 전이까지 들었는지는 `status` 가 말한다.
  Future<Changes> changes({
    String? machine,
    required int since,
    int wait = Changes.longPollSecs,
  }) async {
    final j = await _getJson(
      'term/changes',
      query: {'since': '$since', 'wait': '$wait'},
      machine: machine,
      // 서버가 기다리는 시간 위에 관문 왕복을 얹는다 — 그보다 길면 끊긴 것이다.
      timeout: Duration(seconds: wait + 10),
    );
    final epoch = j is Map ? j['epoch'] : null;
    if (epoch is! num) {
      throw const ServerException('변경 알림을 모르는 버전', status: 404);
    }
    return Changes(
      epoch: epoch.toInt(),
      status: j is Map && j['status'] == true,
    );
  }

  Future<List<Machine>> machines() async {
    final j = await _getJson('machines');
    final list = j is Map ? j['machines'] : null;
    final hub = [
      if (list is List)
        for (final m in list)
          if (m is Map)
            Machine(
              label: m['label'] as String? ?? '',
              route: m['route'] as String? ?? m['label'] as String? ?? '',
              online: m['online'] == true,
              agoSecs: (m['ago_secs'] as num?)?.toInt(),
              rttMs: (m['rtt_ms'] as num?)?.toInt(),
              panes: _panesFrom(
                m['panes'],
                machine: m['route'] as String? ?? m['label'] as String?,
              ),
            ),
    ];
    return account == null ? hub : withAccountMachines(hub, await _accountMachines());
  }

  /// 관문에 지금 계정으로 붙어 있는 기기. 옛 관문·끊김이면 null — 기준 기기의 명부만 쓴다.
  Future<Object?> _accountMachines() async {
    final a = account;
    if (a == null) return null;
    try {
      final res = await _client
          .get(a.origin.resolve('/relay/account-machines'))
          .timeout(const Duration(seconds: 10));
      return res.statusCode == 200 ? jsonDecode(utf8.decode(res.bodyBytes)) : null;
    } catch (_) {
      return null;
    }
  }

  Future<List<({String route, String label, bool preferred})>> vaultMachines() async {
    final live = await _accountMachines();
    final machines = live is Map ? live['machines'] : null;
    if (machines is! List) return const [];
    return [
      for (final m in machines.whereType<Map>())
        if (m['id'] is String && (m['id'] as String).isNotEmpty)
          (
            route: '~${m['id']}',
            label: m['machine'] as String? ?? m['id'] as String,
            preferred: [
              m['machine'],
              if (m['aliases'] case final List aliases) ...aliases,
            ].whereType<String>().any(
              (name) => name.toLowerCase().replaceAll('-', '') == 'nachoneko',
            ),
          ),
    ];
  }

  Future<http.Response> vaultRequest(
    String machine,
    String method,
    String path, {
    Map<String, String>? query,
    String? body,
    required Duration timeout,
  }) async {
    if (_closed || _kasanet == null) {
      throw const ServerException('카사넷을 사용할 수 없어요.');
    }
    final changed = Completer<Uri>();
    final router = _kasanet!;
    void connected() {
      final base = router.base(machine);
      if (base != null && !changed.isCompleted) changed.complete(base);
    }

    void onClose() {
      if (!changed.isCompleted) {
        changed.completeError(const ServerException('카사넷 연결이 종료됐어요.'));
      }
    }

    router.addListener(connected);
    addCloseListener(onClose);
    Uri base;
    try {
      connected();
      base = await changed.future.timeout(
        const Duration(seconds: 8),
        onTimeout: () => throw const ServerException('볼트 기기의 카사넷 연결을 확인해 주세요.'),
      );
    } finally {
      router.removeListener(connected);
      removeCloseListener(onClose);
    }
    final uri = base.resolve('vault/$path').replace(queryParameters: query);
    final stop = Completer<void>();
    final request = http.AbortableRequest(method, uri, abortTrigger: stop.future);
    if (body != null) {
      request.headers['content-type'] = 'application/json; charset=utf-8';
      request.bodyBytes = utf8.encode(body);
    }
    try {
      return await _client.sendDirect(request).then(http.Response.fromStream).timeout(timeout);
    } finally {
      stop.complete();
    }
  }

  /// 데스크톱을 바꾸는 요청 한 번의 상한. 데스크톱은 받은 일을 바로 하고 답한다(관문 왕복 1초 안팎) — 첫 시도가
  /// 이보다 늦으면 길이 죽은 것으로 보고 관문으로 다시 보낸다.
  @visibleForTesting
  static Duration mutateFirstWait = const Duration(seconds: 8);
  @visibleForTesting
  static Duration mutateRetryWait = const Duration(seconds: 15);

  /// 같은 표식의 다시 보내기를 한 번만 하는 데스크톱(`/version` 의 `replay`, `http/replay.rs`). 기계 route, 기본 기계는 빈 문자열.
  final Set<String> _replay = {};

  Future<bool> _replayable(String? machine) async {
    if (_replay.contains(machine ?? '')) return true;
    try {
      final v = await _getJson('version', machine: machine, timeout: const Duration(seconds: 5));
      if (v is Map && v['replay'] == true) _replay.add(machine ?? '');
    } catch (_) {}
    return _replay.contains(machine ?? '');
  }

  /// 데스크톱을 바꾸는 요청 하나. 길에서 끊기거나 [first] 안에 답이 없으면 같은 표식(`x-kasa-request-id`)으로 관문에
  /// 두 번까지 다시 보낸다 — 셀룰러에서 카사넷 직통이 죽어도 입구는 알아챌 때까지 「직통」이라 답하고 요청을 삼켜, 키
  /// 입력·사진·칸 닫기가 시간 상한도 없이 멈췄다(10-31). 다시 보내기는 그 표식을 한 번만 하는 데스크톱에만 —
  /// [deduped] 면 몸통의 표식으로 이미 거르는 창구다. 옛 데스크톱에는 첫 시도를 길게 한 번만 한다.
  Future<http.Response> _mutate(
    String path, {
    Map<String, String>? query,
    String? machine,
    Object? json,
    List<int>? bytes,
    String contentType = 'application/json',
    String? id,
    Duration? first,
    Duration? retry,
    bool deduped = false,
  }) async {
    final mark = id ?? _messageId();
    final body = bytes ?? (json == null ? const <int>[] : utf8.encode(jsonEncode(json)));
    final head = uri(path, query: query, machine: machine);
    final direct = isDirect(head);
    // 다시 보낼 곳 — 직통이었으면 그 입구가 가리키던 기계의 관문 경로.
    final route = direct ? _kasanet?.machineOf(head) : machine;
    final via = route == null || route.isEmpty ? null : route;
    final known = deduped || _replay.contains(via ?? '');
    for (var attempt = 0;; attempt++) {
      final target = attempt == 0
          ? head
          : (direct ? _gatewayOf(head) : null) ?? _gatewayUri(path, query: query, machine: machine);
      final abort = Completer<void>();
      final request = http.AbortableRequest('POST', target, abortTrigger: abort.future)
        ..headers['content-type'] = contentType
        ..headers['x-kasa-request-id'] = mark
        ..bodyBytes = body;
      final wait = attempt == 0 && known ? first ?? mutateFirstWait : retry ?? mutateRetryWait;
      try {
        return await _client.send(request).then(http.Response.fromStream).timeout(wait);
      } catch (_) {
        // 시간 초과로 버린 요청이 묶음 연결을 쥔 채 남지 않게.
        if (!abort.isCompleted) abort.complete();
        if (attempt >= 2 || isClosed || !(deduped || await _replayable(via))) {
          throw ServerException('${describe()} 에 닿지 못했다');
        }
        freshConnections();
        await Future<void>.delayed(Duration(milliseconds: 600 * (attempt + 1)));
      }
    }
  }

  /// 답장 한 줄. 서버가 Ctrl-U·bracketed paste·짧은 지연 뒤 Enter 를 맡으므로
  /// 여기서는 글만 준다 — 소켓으로 `글\r` 을 한 번에 쏘면 Enter 가 먹힌다.
  Future<void> send(String pane, String text, {String? machine}) async {
    final res = await _mutate(
      'send',
      query: {'surface': pane},
      machine: machine,
      json: {'text': text, 'submit': true},
    );
    if (res.statusCode != 200) {
      throw ServerException('답장이 안 갔다 (${res.statusCode})');
    }
  }

  /// 대화 보기의 입력 — 원본이 넣는다(`/term/chat-send`): 데스크톱 입력칸이 빌 때 붙여넣고(초안·한글 조합·승인 창은
  /// 기다린다), 일하는 칸이면 진행 중인 턴 안으로 든다. 그 창구를 모르는 옛 데스크톱은 [send].
  ///
  /// 길에서 끊기거나 답이 없으면 같은 표식(`message_id`)으로 두 번까지 다시 보낸다 — 다른 앱에 다녀온 직후엔 망이
  /// 늦게 붙어 첫 요청이 관문에 못 닿고 「닿지 못했다」가 떴다(10-13). 데스크톱은 받는 순간 표식을 잡아, 받는 중이거나
  /// 이미 넣은 표식이면 다시 넣지 않고 받았다고 답한다 — 그래서 시간 초과도 다시 보내도 된다.
  ///
  /// 몸통의 표식은 [_mutate] 의 표식보다 먼저 생겼다 — 그것을 아는 옛 데스크톱에도 다시 보내도 된다.
  Future<void> chatSend(String pane, String text, {String? machine}) async {
    final id = _messageId();
    final res = await _mutate(
      'term/chat-send',
      machine: machine,
      // from — 데스크톱이 글 끝에 「⟦폰⟧」·「⟦태블릿⟧」 꼬리표를 붙인다(세션이 어디서 온 말인지 안다).
      json: {'surface': pane, 'text': text, 'message_id': id, 'from': originFrom()},
      id: id,
      deduped: true,
    );
    if (res.statusCode == 404 || res.statusCode == 405) {
      return send(pane, text, machine: machine);
    }
    final Object? body;
    try {
      body = jsonDecode(utf8.decode(res.bodyBytes));
    } catch (_) {
      throw ServerException('답장이 안 갔다 (${res.statusCode})');
    }
    if (res.statusCode != 200 || body is! Map || body['ok'] != true) {
      final why = body is Map && body['error'] is String ? ' · ${body['error']}' : '';
      throw ServerException('답장이 안 갔다$why');
    }
  }

  /// 그 칸 mod 의 지금 — 일 상태·도는 도구·승인 요청(입력 원문까지). [seq] 를 주면 바뀔 때까지 서버가 쥔다.
  /// 그 창구를 모르는 옛 데스크톱이면 null.
  Future<ModLive?> modLive(String pane, {String? machine, int? seq, int waitMs = 8000}) async {
    final Object? body;
    try {
      body = await _getJson(
        'term/mod-live',
        query: {
          'surface': pane,
          if (seq != null) 'seq': '$seq',
          if (seq != null) 'wait_ms': '$waitMs',
        },
        machine: machine,
        timeout: Duration(milliseconds: waitMs + 15000),
      );
    } on ServerException catch (e) {
      if (e.status == 404) return null;
      rethrow;
    }
    return body is Map ? ModLive.fromJson(body) : null;
  }

  /// 그 칸의 「지금」(데스크톱 Info 맨 위 카드) — 거울 기기와 같은 `/term/pane-info`. [since] 가 직전 답의 seq 면
  /// 바뀌거나 [waitMs](원본 상한 8초)가 지날 때까지 쥔다. 이 길이 없는 옛 데스크톱(404)은 `update_needed`.
  Future<PaneInfoAnswer> paneInfo(Pane pane, {String? since, int waitMs = 8000}) async {
    final Object? body;
    try {
      body = await _getJson(
        'term/pane-info',
        query: {
          'schema': paneInfoSchema,
          'pane': pane.id,
          'surface_key': pane.surfaceKey ?? '',
          'wait_ms': '$waitMs',
          'since': ?since,
        },
        machine: pane.machine,
        timeout: Duration(milliseconds: waitMs + 15000),
      );
    } on ServerException catch (e) {
      if (e.status == 404) return const PaneInfoAnswer(error: 'update_needed');
      rethrow;
    }
    return PaneInfoAnswer.fromJson(body);
  }

  /// 승인 요청에 답한다 — 원격 승인 계약과 같은 요청 id 로 그 칸 mod 에 닿는다. 거절이면 [message] 가 까닭.
  Future<void> modDecide(
    String pane, {
    required String session,
    required String id,
    required bool allow,
    String message = '',
    String? machine,
  }) async {
    final res = await _mutate(
      'term/mod-decide',
      machine: machine,
      json: {
        'surface': pane,
        'session': session,
        'id': id,
        'decision': allow ? 'allow' : 'deny',
        'message': message,
        'by': 'phone',
      },
    );
    final body = res.statusCode == 200 ? jsonDecode(utf8.decode(res.bodyBytes)) : null;
    if (body is! Map || body['ok'] != true) {
      final why = body is Map ? '${body['error']}' : '${res.statusCode}';
      throw ServerException('답이 안 갔다 ($why)');
    }
  }

  /// 대화 보기의 재료 — pane 에 묶인 transcript 의 `offset` 이후 줄. 0 이면 꼬리 창을
  /// `reset` 으로 준다. 아직 묶인 기록이 없으면(셸·막 띄운 claude) null.
  /// [waitMs] 를 주면 새 줄이 없을 때 서버가 그 칸의 다음 대화 행까지 쥐었다가 답한다(긴 폴링). 그 길을
  /// 모르는 옛 서버와 mod 없는 칸은 바로 답한다.
  /// 셸 칸의 명령 묶음(OSC 133) — `docs/mirror-render.md`. [since] 가 지금 도장과 같으면
  /// 바뀔 때까지 [waitMs] 기다렸다 답한다. [block] 은 그 블록 하나를 줄 상한 없이.
  /// `/term/blocks` 를 모르는 옛 데스크톱이면 404 [ServerException] 이다.
  Future<Map<String, Object?>?> shellBlocks(
    String pane, {
    String? machine,
    int? since,
    int have = 0,
    int? block,
    int? waitMs,
  }) async {
    final body = await _getJson(
      'term/blocks',
      query: {
        'pane': pane,
        'have': '$have',
        if (since != null) 'since': '$since',
        if (block != null) 'block': '$block',
        if (waitMs != null) 'wait': '$waitMs',
      },
      machine: machine,
      timeout: Duration(milliseconds: (waitMs ?? 0) + 15000),
    );
    if (body is! Map || body['ok'] != true) return null;
    return body.cast<String, Object?>();
  }

  /// [text] 로 시작하는 지난 명령 — 그 셸의 지금 폴더에서 쳤던 것이 먼저(데스크톱 흐린 글자와 같은 차례).
  /// 모르는 옛 데스크톱이면 404 [ServerException] 이다.
  Future<List<String>> shellSuggest(String pane, String text, {String? machine}) async {
    final body = await _getJson(
      'term/suggest',
      query: {'pane': pane, 'text': text},
      machine: machine,
      timeout: const Duration(seconds: 5),
    );
    final commands = body is Map ? body['commands'] : null;
    return [
      if (commands is List)
        for (final c in commands)
          if (c is String) c,
    ];
  }

  /// 원본 기기 폴더 한 층과 줄마다 git 표시 — 빈 셸 명령 보기의 트리(`/term/tree?git=1`).
  /// 이름 후보만 볼 때는 [git] 을 끈다 — 원본이 git 을 돌지 않아 빠르다.
  Future<List<TreeEntry>> shellTree(String path, {String? machine, bool git = true}) async {
    final body = await _getJson(
      'term/tree',
      query: {'path': path, if (git) 'git': '1'},
      machine: machine,
      timeout: const Duration(seconds: 15),
    );
    if (body is! Map) throw const ServerException('폴더 목록을 못 받았어요');
    if (body['ok'] != true) {
      throw ServerException(body['error'] is String ? body['error'] as String : '폴더 목록을 못 받았어요');
    }
    return TreeEntry.parseAll(body['entries']);
  }

  /// [source] 는 [offset] 이 가리키는 파일(지난 답의 `source`) — 그 칸이 다른 파일로 옮겨 갔으면 서버가 새 파일
  /// 꼬리를 `reset` 으로 준다. 옛 서버는 `source` 를 모르고 빈 글로 온다.
  Future<({String raw, int offset, bool reset, String source})?> transcriptRaw(
    String pane,
    int offset, {
    String? machine,
    int? waitMs,
    String source = '',
  }) async {
    final body = await _getJson(
      'transcript-raw',
      query: {
        'surface': pane,
        'offset': '$offset',
        'pictures': 'ref',
        if (source.isNotEmpty) 'source': source,
        if (waitMs != null) 'wait_ms': '$waitMs',
      },
      machine: machine,
      // 기다리지 않는 첫 받기도 상한이 있어야 한다 — 없으면 뒤에 다녀와 죽은 연결에 매달린 받기가 끝나지 않아
      // 대화가 지난번 화면에 멈춘다.
      timeout: Duration(milliseconds: (waitMs ?? 0) + 15000),
    );
    if (body is! Map || body['ok'] != true) return null;
    final next = body['offset'];
    return (
      raw: body['raw'] is String ? body['raw'] as String : '',
      offset: next is int ? next : offset,
      reset: body['reset'] == true,
      source: body['source'] is String ? body['source'] as String : '',
    );
  }

  /// 대화 기록의 한 자리에 있는 그림. [source] 는 그 자리를 알려 준 기록 파일이다.
  Future<Uint8List> transcriptPicture(Pane pane, {required String source, required int at, required int n}) => imageBytes(
    uri('transcript-picture', query: {'surface': pane.id, 'source': source, 'at': '$at', 'n': '$n'}, machine: pane.machine),
  );

  /// 보관 형식의 한 쪽 — [before] 가 없으면 끝 쪽, 있으면 그 앞 한 쪽(파일 8MB, 걸러서 보통 1~2MB).
  Future<({String raw, int offset, bool reset, String source, int start})> conversationArchivePage(
    Pane pane, {
    int? before,
    String source = '',
  }) async {
    final body = await _getJson('conversation-archive', machine: pane.machine, query: {
      'surface': pane.id,
      'page': '1',
      if (before != null) 'before': '$before',
      if (source.isNotEmpty) 'source': source,
    });
    if (body is! Map<String, dynamic> || body['ok'] != true || body['archive_version'] != 1) {
      throw const ServerException('앞 대화를 받지 못했어요');
    }
    final raw = body['raw'], offset = body['offset'], start = body['start'];
    // 쪽을 모르는 이전 버전은 `start` 없이 처음부터 조각으로 답한다.
    if (start is! int) throw const ServerException('이 기기의 카사텀을 업데이트하면 앞 대화를 볼 수 있어요');
    if (raw is! String || offset is! int) throw const ServerException('앞 대화 조각을 읽지 못했어요');
    return (
      raw: raw,
      offset: offset,
      reset: body['reset'] == true,
      source: body['source'] is String ? body['source'] as String : '',
      start: start,
    );
  }

  /// Existing native paste path sets the clipboard on the actual harness host;
  /// the server also forwards through nested mirrors. This does not press Enter.
  static const maxImageBytes = 32 << 20;

  Future<void> pasteImage(String pane, List<int> png, {String? machine}) async {
    if (pane.isEmpty || png.isEmpty || png.length > maxImageBytes) {
      throw const ServerException(
        '사진이나 첨부할 창을 확인해 주세요. 사진은 32 MB까지 첨부할 수 있어요.',
      );
    }
    // 올리는 시간만큼 더 기다린다 — 셀룰러 오르막을 초당 256KB 로 잡는다.
    final upload = Duration(milliseconds: png.length ~/ 256);
    final http.Response res;
    try {
      res = await _mutate(
        'paste-image',
        query: {'surface': pane},
        machine: machine,
        bytes: png,
        contentType: 'image/png',
        first: mutateFirstWait + upload,
        retry: mutateRetryWait + upload,
      );
    } on ServerException {
      throw const ServerException('사진 전송을 확인하지 못했어요. 창을 확인한 뒤 다시 시도해 주세요.');
    }
    if (res.statusCode != 200) {
      throw ServerException('사진이 첨부되지 않았어요 (${res.statusCode}).');
    }
    final Object? result;
    try {
      result = jsonDecode(utf8.decode(res.bodyBytes));
    } catch (_) {
      throw const ServerException('사진 첨부 응답을 읽지 못했어요. 창을 먼저 확인해 주세요.');
    }
    if (result is! Map || result['ok'] != true) {
      // Server errors can include local paths/tunnel credentials: show a safe
      // actionable message rather than reflecting arbitrary response text.
      throw const ServerException('사진을 붙이지 못했어요. 연결과 캐릭터 입력창을 확인해 주세요.');
    }
  }

  /// 데스크톱 `attach-file` 본문 상한(64 MB)보다 조금 아래 — 넘김 머리까지 들어가게.
  static const maxFileBytes = 60 << 20;

  /// 사진 아닌 파일을 그 칸이 도는 기계에 두고 그 절대 경로를 돌려받는다 — 학생은 파일을 경로로 읽는다
  /// (docs/phone-attachments.md). 옛 데스크톱은 이 주소가 없다.
  Future<String> attachFile(String pane, String name, List<int> bytes, {String? machine}) async {
    if (bytes.isEmpty || bytes.length > maxFileBytes) {
      throw const ServerException('비어 있거나 너무 큰 파일이에요. 파일은 60 MB까지 붙일 수 있어요.');
    }
    final upload = Duration(milliseconds: bytes.length ~/ 256);
    final http.Response res;
    try {
      res = await _mutate(
        'attach-file',
        query: {'surface': pane, 'name': name},
        machine: machine,
        bytes: bytes,
        contentType: 'application/octet-stream',
        first: mutateFirstWait + upload,
        retry: mutateRetryWait + upload,
      );
    } on ServerException {
      throw const ServerException('파일 전송을 확인하지 못했어요. 다시 시도해 주세요.');
    }
    if (res.statusCode == 404 || res.statusCode == 405) {
      throw const ServerException('컴퓨터 카사텀을 업데이트해 주세요 — 지금 버전은 파일을 받지 못해요.');
    }
    Object? result;
    try {
      result = res.statusCode == 200 ? jsonDecode(utf8.decode(res.bodyBytes)) : null;
    } catch (_) {}
    final path = result is Map && result['ok'] == true ? result['path'] : null;
    if (path is! String || path.isEmpty) {
      throw ServerException('파일을 넘기지 못했어요 (${res.statusCode}).');
    }
    return path;
  }

  /// 관문에 올라온 Ad Hoc 버전. 관문은 관리자 계정에게만 준다 — 옛 주소 연결·다른 계정·옛 관문·끊김이면 null.
  Future<AppRelease?> latestRelease() async => (await watchRelease())?.release;

  /// [have] 를 주면 관문이 그 빌드와 다른 버전이 올라올 때까지 최대 [hold] 붙들었다 올라오는 즉시 답한다.
  /// 묻지 못했으면(옛 주소 연결·다른 계정·끊김) null.
  Future<ReleaseWatch?> watchRelease({String? have, Duration hold = const Duration(seconds: 40)}) async {
    final a = account;
    if (a == null) return null;
    final path = have == null ? '/relay/install/latest' : '/relay/install/latest?have=${Uri.encodeQueryComponent(have)}&wait=${hold.inSeconds}';
    try {
      final res = await _client
          .get(a.origin.resolve(path))
          .timeout(const Duration(seconds: 10) + (have == null ? Duration.zero : hold));
      if (res.statusCode != 200) return null;
      final body = jsonDecode(res.body) as Map;
      return ReleaseWatch(_release(body['release']), waits: body['waits'] == true);
    } catch (_) {
      return null;
    }
  }

  static AppRelease? _release(Object? r) {
    if (r is! Map) return null;
    final (version, build) = (r['version'], r['build']);
    final install = Uri.tryParse('${r['install']}');
    if (version is! String || build is! String || install?.scheme != 'itms-services') return null;
    return AppRelease(version, build, install!);
  }

  /// 애플에서 받은 푸시 토큰을 맡긴다 — 서버가 학생 대기·끝냄·쪽지 때 이 폰으로 쏜다.
  Future<bool> registerPushToken(String token, String env) async {
    final http.Response res;
    try {
      res = await _client.post(
        uri('term/push-token'),
        headers: {'content-type': 'application/json'},
        // 알림 확장이 학생 얼굴을 받아 올 주소 — 확장은 이 앱의 열쇠고리를 못 본다.
        body: jsonEncode({'token': token, 'env': env, 'root': root.toString()}),
      );
    } catch (_) {
      throw ServerException('${describe()} 에 닿지 못했다');
    }
    if (res.statusCode != 200) {
      throw ServerException('알림 등록이 안 됐다 (${res.statusCode})');
    }
    try {
      final reply = jsonDecode(res.body) as Map<String, dynamic>;
      if (reply['ok'] != true) throw ServerException('알림 등록이 안 됐다');
      return reply['ready'] == true;
    } catch (_) {
      throw ServerException('알림 등록 응답을 확인하지 못했다');
    }
  }

  /// 연결 서버를 바꾸거나 연결을 지울 때 옛 발신자의 등록을 걷는다.
  Future<void> unregisterPushToken(String token) async {
    try {
      final res = await _client.post(
        uri('term/push-token'),
        headers: {'content-type': 'application/json'},
        body: jsonEncode({'token': token, 'remove': true}),
      );
      if (res.statusCode != 200) throw ServerException('이전 알림 등록 해제가 안 됐다');
    } catch (_) {
      throw ServerException('이전 알림 등록 해제가 안 됐다');
    }
  }

  /// 화면 배치를 만지는 소켓 명령 — `POST cmd` 는 `kasaterm-cli` 와 이름·인자가 같다
  /// (surface.split·swap·close, window.new·rename·close). 서버가 허용 목록으로 거른다.
  Future<Map<String, dynamic>> cmd(
    String method,
    Map<String, Object?> params, {
    String? machine,
  }) async {
    final res = await _mutate(
      'cmd',
      machine: machine,
      json: {'method': method, 'params': params},
    );
    Object? body;
    try {
      body = jsonDecode(res.body);
    } catch (_) {
      body = null;
    }
    final map = body is Map<String, dynamic> ? body : <String, dynamic>{};
    if (res.statusCode != 200 || map['ok'] != true) {
      final err = map['error'];
      final why = err is Map
          ? (err['message'] ?? err.toString())
          : (err ?? 'HTTP ${res.statusCode}');
      throw ServerException('$why');
    }
    return map;
  }

  /// pane 닫기 — 데스크톱에서 × 를 누른 것과 같다(되살리기 대열에 남는다).
  Future<void> closePane(String pane, {String? machine}) async {
    await desktopAction(
      'close-pane',
      query: {'surface': pane},
      machine: machine,
    );
  }

  /// `from` 옆에 셸 pane 하나 — 방향은 서버가 pane 모양을 보고 고른다.
  Future<void> splitPane(String from, {String? machine}) => cmd(
    'surface.split',
    {'from': from, 'direction': 'auto'},
    machine: machine,
  );

  Future<void> swapPanes(String a, String b, {String? machine}) =>
      cmd('surface.swap', {'a': a, 'b': b}, machine: machine);

  Future<void> newWindow({String? machine}) =>
      cmd('window.new', const {}, machine: machine);

  /// 방 이름은 그 방의 pane 하나로 짚는다 — 소켓 규약이 창 번호 대신 surface 를 받는다.
  Future<void> renameWindow(String surface, String title, {String? machine}) =>
      cmd('window.rename', {
        'surface_id': surface,
        'title': title,
      }, machine: machine);

  Future<void> closeWindow(int idx, {String? machine}) =>
      cmd('window.close', {'idx': idx}, machine: machine);

  Uri avatar(String slug, {String? machine}) =>
      uri('term/avatar/${Uri.encodeComponent(slug)}.png', machine: machine);

  /// 걷는 그림 시트 주소 — 받는 것은 [walkSheet].
  /// [motion] 이 `wave`(내 차례)·`cheer`(끝남)면 그 몸짓 — 모르는 옛 서버는 404 라 얼굴로 선다.
  Uri walk(String slug, {String? machine, String motion = 'walk'}) => uri(
    '${motion == 'walk' ? 'term/walk' : 'term/pose/$motion'}/${Uri.encodeComponent(slug)}.png',
    machine: machine,
  );

  /// 학생이 서 있는 움직임 — 그 데스크톱이 지금 입힌 테마의 idle 그림(GIF). 없으면 404.
  Uri standing(String slug, {String? machine}) =>
      uri('character-sprite', query: {'slug': slug, 'motion': 'gif'}, machine: machine);

  /// 데스크톱 설정 캐릭터 탭과 같은 테마 카드 — 폰엔 테마 폴더가 없어 고를 후보는 붙은 데스크톱 것을 본다.
  Future<Map<String, Object?>> characterChoices() async {
    final j = await _getJson('settings/characters', timeout: const Duration(seconds: 15));
    if (j is! Map) throw ServerException('${describe()} 응답을 읽지 못했다 (settings/characters)');
    return j.cast<String, Object?>();
  }

  /// 테마 하나의 명단(`__base` = 번들). 없는 테마면 404.
  Future<Object?> themeRoster(String key) =>
      _getJson('theme-roster', query: {'id': key}, timeout: const Duration(seconds: 15));

  /// 그 테마 폴더의 얼굴. 번들은 테마를 안 준다 — 데스크톱 설정 카드와 같은 길.
  Uri characterFace(String slug, String themeId) =>
      uri('character-face', query: {'slug': slug, if (themeId.isNotEmpty) 'theme': themeId});

  /// 그 기기의 디스크 지키기 상태(`/term/disk`). 그 길이 없는 이전 버전이면 null.
  Future<DiskStatus?> disk({String? machine}) async {
    try {
      final j = await _getJson('term/disk', machine: machine);
      return j is Map ? DiskStatus.fromJson(j.cast<String, Object?>()) : null;
    } on ServerException catch (e) {
      if (e.status == 404) return null;
      rethrow;
    }
  }

  /// 종 목록 — 사람에게 간 알림의 기록. 최근 것부터. 옛 데스크톱이 주는 나쵸 쪽지·페이지 쪽지는 뺀다.
  Future<List<Note>> notes({String? machine}) async {
    final j = await _getJson('term/notes', machine: machine);
    return [
      if (j is List)
        for (final e in j)
          if (e is Map && Note.kinds.contains(e['kind']))
            Note.fromJson(e.cast<String, Object?>(), machine: machine),
    ];
  }

  Future<Note?> notificationNote(int id, {String? machine}) async {
    final data = await _getJson('term/notes', query: {'notification_id': '$id'}, machine: machine);
    if (data is! Map || data['id'] != id) return null;
    return Note.fromJson(data.cast<String, Object?>(), machine: machine);
  }

  Future<List<int>> readNotificationIds(String? machine) async {
    final data = await _getJson('term/notes', query: {'read_ids': '1'}, machine: machine, timeout: const Duration(seconds: 10));
    return data is List ? data.whereType<int>().toList() : const [];
  }

  Future<List<int>> markPaneRead(Pane pane) async {
    final surface = pane.surfaceKey;
    if (surface == null || surface.isEmpty || pane.mirrorOf != null) return const [];
    final data = await _postJsonOk('term/notes/read', {
      'pane': pane.id,
      'target': {'surface': surface, 'session': pane.agentSessionId},
    }, machine: pane.machine);
    final ids = data['read_ids'];
    return ids is List ? ids.whereType<int>().toList() : const [];
  }

  Future<void> markNotesRead({
    List<int> ids = const [],
    bool all = false,
    String? machine,
  }) async {
    await _mutate(
      'term/notes/read',
      machine: machine,
      json: {'ids': ids, 'all': all},
    );
  }

  /// 옆으로 밀어 지운 쪽지 — 서버 파일에서도 사라진다(사진 포함).
  Future<void> deleteNotes({
    List<int> ids = const [],
    bool all = false,
    String? machine,
  }) async {
    await _mutate(
      'term/notes/delete',
      machine: machine,
      json: {'ids': ids, 'all': all},
    );
  }

  /// 폰에서 복사한 것을 데스크톱 클립보드로 — 데스크톱 「최근 복사」 맨 위에 선다.
  Future<void> clipboardPush(
    String text, {
    bool secret = false,
    String? machine,
  }) => _postOk('term/clipboard', {
    'text': text,
    'secret': secret,
  }, machine: machine);

  Future<void> _postOk(
    String path,
    Map<String, Object?> body, {
    String? machine,
  }) async {
    await _postJsonOk(path, body, machine: machine);
  }

  Future<Map<String, Object?>> _postJsonOk(
    String path,
    Map<String, Object?> body, {
    String? machine,
  }) async {
    final res = await _mutate(path, machine: machine, json: body);
    final j = res.statusCode == 200 ? jsonDecode(res.body) : null;
    if (j is! Map || j['ok'] != true) {
      throw ServerException(
        (j is Map ? j['error'] as String? : null) ?? '안 됐다 (${res.statusCode})',
      );
    }
    return j.cast<String, Object?>();
  }

  void close() {
    if (_closed) return;
    _closed = true;
    onUnauthorized = null;
    _kasanet?.dispose();
    _kasanet = null;
    _client.close();
    for (final listener in List.of(_closeListeners)) {
      listener();
    }
    _closeListeners.clear();
  }
}

/// 나쵸가 남긴 학생 쪽지 한 장(서버 notes.rs).
/// 학생이 사람에게 보여 줄 페이지가 갈 곳. `phone` 이면 쪽지로 온다.
class BrowserTarget {
  const BrowserTarget({
    required this.machine,
    required this.candidates,
    required this.local,
    required this.phone,
  });

  /// 고른 기계 라벨 — 빈 문자열이면 주소가 가리키는 그 기계.
  final String machine;
  final List<String> candidates;

  /// 그 기계가 명부에서 불리는 이름 — 다른 기계에 같은 선택을 전할 때 쓴다.
  final String local;
  final bool phone;
}

/// 기기의 남은 공간과 큰 곳 — 데스크톱 디스크 지키기(docs/disk-guard.md)가 낸 값.
class DiskStatus {
  const DiskStatus({
    required this.free,
    required this.level,
    required this.warnFree,
    this.big = const [],
    this.freed = 0,
  });

  factory DiskStatus.fromJson(Map<String, Object?> j) {
    int n(Object? v) => (v as num?)?.toInt() ?? 0;
    final pass = j['last_pass'];
    return DiskStatus(
      free: n(j['free']),
      level: j['level'] as String? ?? 'ok',
      warnFree: n(j['warn_free']),
      big: [
        for (final p in (j['big'] as List?) ?? const [])
          if (p is Map && p['label'] is String) (label: p['label'] as String, bytes: n(p['bytes'])),
      ],
      freed: pass is Map ? n(pass['freed']) : 0,
    );
  }

  final int free;

  /// `ok` · `low`(문턱 아래) · `critical`(곧 앱이 멈출 만큼).
  final String level;
  final int warnFree;

  /// 크기만 잰 큰 곳 — 자동으로 지우지 않는다.
  final List<({String label, int bytes})> big;

  /// 마지막 정리가 지운 빌드 산출물.
  final int freed;

  bool get warn => level != 'ok';
  bool get critical => level == 'critical';

  static String size(int bytes) {
    final gib = bytes / (1 << 30);
    return gib >= 10 ? '${gib.toStringAsFixed(0)}GB' : '${gib.toStringAsFixed(1)}GB';
  }

  String get headline => '디스크 ${size(free)} 남음';

  /// 둘째 줄 — 큰 곳이 먼저, 없으면 지운 것, 그것도 없으면 문턱.
  String get detail {
    final parts = <String>[
      if (big.isNotEmpty) '큰 곳 · ${big.take(2).map((p) => '${p.label} ${size(p.bytes)}').join(' · ')}',
      if (freed > 0) '빌드 산출물 ${size(freed)} 지움',
    ];
    return parts.isEmpty ? '문턱 ${size(warnFree)}' : parts.join('\n');
  }
}

/// 종 목록 한 줄 — 사람에게 간 알림 하나(데스크톱 `kasa_students::notes`).
class Note {
  const Note({
    required this.id,
    required this.pane,
    required this.character,
    required this.kind,
    required this.summary,
    required this.when,
    required this.read,
    this.machine,
    this.surface,
    this.sessionId,
  });

  /// 알림 두 가지 — 고를 것(permission · question · blocked)과 완료(done). 데스크톱 `notes::KINDS`.
  static const kinds = {'permission', 'question', 'blocked', 'done'};

  final int id;
  final String pane;
  final String character;
  final String kind;

  /// 알림 본문 — 학생이 선생님께 하는 말.
  final String summary;
  final DateTime when;
  final bool read;
  final String? machine;

  final String? surface;
  final String? sessionId;

  bool matchesPane(Pane view) => surface == null
      ? pane == view.id
      : surface == view.surfaceKey && sessionId == view.agentSessionId;

  String get key => '${machine ?? ''}|$id';

  Note copyWith({bool? read}) => Note(
    id: id,
    pane: pane,
    character: character,
    kind: kind,
    summary: summary,
    when: when,
    read: read ?? this.read,
    machine: machine,
    surface: surface,
    sessionId: sessionId,
  );

  static Note fromJson(Map<String, Object?> j, {String? machine}) => Note(
    id: (j['id'] as num?)?.toInt() ?? 0,
    pane: j['pane'] as String? ?? '',
    character: j['character'] as String? ?? '',
    kind: j['kind'] as String? ?? '',
    summary: j['summary'] as String? ?? '',
    when: DateTime.fromMillisecondsSinceEpoch(
      ((j['when'] as num?)?.toInt() ?? 0) * 1000,
    ),
    read: j['read'] == true,
    machine: machine,
    surface: switch (j['target']) {
      {'surface': final String surface} => surface,
      _ => null,
    },
    sessionId: switch (j['target']) {
      {'session': final String session} => session,
      _ => null,
    },
  );
}

/// 카사넷을 배우는 두 요청 — 늘 관문으로 간다(데스크톱은 관문을 거친 주인 폰 등록만 받는다).
class _KasanetGateway implements KasanetGateway {
  _KasanetGateway(this.server);
  final Server server;

  @override
  Future<Map<String, Object?>?> version(String? machine) async {
    final res = await server._client
        .get(server._gatewayUri('version', machine: machine))
        .timeout(const Duration(seconds: 10));
    if (res.statusCode != 200) return null;
    final j = jsonDecode(utf8.decode(res.bodyBytes));
    if (j is! Map) return null;
    if (j['replay'] == true) {
      final id = j['machine_id'];
      server._replay.addAll([machine ?? '', if (id is String && id.isNotEmpty) '~$id']);
    }
    return j.cast<String, Object?>();
  }

  @override
  Future<Duration?> register(String? machine, String phoneId) async {
    final res = await server._client
        .post(
          server._gatewayUri('kasanet/phone', machine: machine),
          headers: {'content-type': 'application/json'},
          body: jsonEncode({'id': phoneId}),
        )
        .timeout(const Duration(seconds: 10));
    if (res.statusCode >= 500 && res.statusCode != 503) {
      throw ServerException('카사넷 등록 실패', status: res.statusCode);
    }
    if (res.statusCode != 200) return null;
    final ttl = (jsonDecode(utf8.decode(res.bodyBytes)) as Map)['ttl_secs'];
    return ttl is num && ttl > 0 ? Duration(seconds: ttl.toInt()) : null;
  }
}

/// 데스크톱 tell 표식 꼴(`kt1.<unix-ms>.<16자 넘는 16진>`) — 같은 말의 다시 보내기를 데스크톱이 알아본다.
String _messageId() {
  final rand = Random.secure();
  final nonce = [for (var i = 0; i < 12; i++) rand.nextInt(256).toRadixString(16).padLeft(2, '0')].join();
  return 'kt1.${DateTime.now().millisecondsSinceEpoch}.$nonce';
}
