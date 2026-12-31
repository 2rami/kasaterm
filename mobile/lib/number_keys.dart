import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

/// 하드웨어 키보드의 숫자 단축키 — 데스크톱과 같다. ⌥1…9 는 기기 줄의 그 번째 기기, ⌘1…9 는 펴 둔 기기의 그 번째 방이다.
enum NumberKeyTarget { device, room }

typedef NumberKey = ({NumberKeyTarget target, int index});

/// 한글 자판이나 ⌥ 로 바뀐 글자(¡·™)여도 같은 키이게 자리(물리 키)로 읽는다.
NumberKey? numberKey(PhysicalKeyboardKey key, {required bool alt, required bool meta, required bool ctrl, required bool shift}) {
  if (alt == meta || ctrl || shift) return null;
  final at = _digits.indexOf(key);
  return at < 0 ? null : (target: alt ? NumberKeyTarget.device : NumberKeyTarget.room, index: at % 9);
}

const _digits = [
  PhysicalKeyboardKey.digit1,
  PhysicalKeyboardKey.digit2,
  PhysicalKeyboardKey.digit3,
  PhysicalKeyboardKey.digit4,
  PhysicalKeyboardKey.digit5,
  PhysicalKeyboardKey.digit6,
  PhysicalKeyboardKey.digit7,
  PhysicalKeyboardKey.digit8,
  PhysicalKeyboardKey.digit9,
  PhysicalKeyboardKey.numpad1,
  PhysicalKeyboardKey.numpad2,
  PhysicalKeyboardKey.numpad3,
  PhysicalKeyboardKey.numpad4,
  PhysicalKeyboardKey.numpad5,
  PhysicalKeyboardKey.numpad6,
  PhysicalKeyboardKey.numpad7,
  PhysicalKeyboardKey.numpad8,
  PhysicalKeyboardKey.numpad9,
];

/// 하드웨어 키보드가 붙어 있나 — iOS `GCKeyboard`(`AppDelegate.swift`)가 알린다. 방 이름의 ⌘번호는 이때만 선다.
class KeyboardAttached extends ValueNotifier<bool> {
  KeyboardAttached._() : super(false);

  static final KeyboardAttached instance = KeyboardAttached._();
  static const _channel = MethodChannel('kasaterm/keyboard');
  bool _watching = false;

  Future<void> watch() async {
    if (_watching) return;
    _watching = true;
    _channel.setMethodCallHandler((call) async {
      if (call.method == 'changed') value = call.arguments == true;
    });
    try {
      value = await _channel.invokeMethod<bool>('attached') ?? false;
    } on MissingPluginException {
      // iOS 가 아니면 키는 듣고 번호만 안 적는다.
    }
  }
}
