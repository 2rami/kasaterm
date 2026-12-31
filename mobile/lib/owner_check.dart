import 'package:flutter/services.dart';

const _channel = MethodChannel('kasaterm/owner_check');

/// 지금 이 폰을 든 사람이 주인인지 Face ID·Touch ID 로 본다. 못 알아보면 폰 암호로 넘어간다.
///
/// 폰이 풀린 채 남의 손에 있을 때를 막는 확인이다. 폰에 암호가 없으면 물어볼 것이 없어 그대로 지난다.
Future<bool> checkOwner(String reason) async {
  try {
    return await _channel.invokeMethod<String>('check', reason) != 'refused';
  } on MissingPluginException {
    return true;
  }
}
