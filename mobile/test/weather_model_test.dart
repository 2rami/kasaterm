import 'package:flutter_test/flutter_test.dart';
import 'package:kasaterm_mobile/weather/model.dart';
import 'package:kasaterm_mobile/weather/store.dart';

void main() {
  const saved = {
    'enabled': true,
    'style': 'showers',
    'behind': false,
    'devices': {'id:mini': 'snow', 'id:book': 'somethingNewer'},
  };

  test('기기마다 고른 날씨는 하는 중에만 쓰고, 안 고른 기기는 공통 날씨다', () {
    final s = WeatherSettings.fromJson(saved);
    expect(s.indicatorOn(IndicatorPhase.working, 'id:mini').weather, WeatherCondition.snow);
    expect(s.indicatorOn(IndicatorPhase.working, 'id:home').weather, WeatherCondition.rain);
    expect(s.indicatorOn(IndicatorPhase.idle, 'id:mini').weather, s.indicator(IndicatorPhase.idle).weather);
    expect(s.devices.keys, ['id:mini'], reason: '모르는 날씨는 공통 날씨로 둔다');
  });

  test('폰에서 다른 값을 바꿔도 데스크톱이 적은 값이 남는다', () {
    final back = WeatherSettings.fromJson(saved).copyWith(amount: RainAmount.rain).toJson();
    expect(back['behind'], false);
    expect(back['devices'], {'id:mini': 'snow'});
    expect(const WeatherSettings().toJson().containsKey('devices'), isFalse);
  });

  test('칸의 경로를 기기 열쇠로 바꾼다', () {
    final store = WeatherStore()..homeDevice = 'home';
    expect(store.deviceOf('~mini'), 'id:mini');
    expect(store.deviceOf(null), 'id:home');
    expect(store.deviceOf('이름으로만 아는 기기'), isNull);
  });
}
