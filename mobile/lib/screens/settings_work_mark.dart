import 'package:flutter/material.dart';

import '../look.dart';
import '../weather/model.dart';
import '../weather/sheet.dart';
import '../weather/store.dart';
import 'controls.dart';

/// 설정 「작업 표시」 — 캐릭터가 일하는 동안 칸에 비를 내릴지 프로세스바를 돌릴지. 데스크톱의 같은 이름 쪽과 짝이다.
class WorkMarkSettingsScreen extends StatefulWidget {
  const WorkMarkSettingsScreen({super.key, this.preview = true});

  /// 떠 있는 설정창에서는 뒤에 진짜 화면이 보여 미리보기를 걷는다.
  final bool preview;

  @override
  State<WorkMarkSettingsScreen> createState() => _WorkMarkSettingsScreenState();
}

class _WorkMarkSettingsScreenState extends State<WorkMarkSettingsScreen> {
  IndicatorPhase _phase = IndicatorPhase.working;

  @override
  Widget build(BuildContext context) => SettingsBackdrop(
    child: Scaffold(
      backgroundColor: Colors.transparent,
      appBar: AppBar(backgroundColor: Colors.transparent, title: const Text('작업 표시')),
      body: LayoutBuilder(
        builder: (context, box) {
          final preview = Padding(
            padding: const EdgeInsets.fromLTRB(Look.pagePad, 4, Look.pagePad, 10),
            child: ValueListenableBuilder<WeatherSettings>(
              valueListenable: weather.settings,
              builder: (context, value, _) => WeatherPreview(
                key: const Key('work-preview'),
                settings: value,
                phase: _phase,
                height: (box.maxHeight * .24).clamp(62.0, 210.0),
              ),
            ),
          );
          final pinned = box.maxHeight >= 430;
          return Column(
            children: [
              if (widget.preview && pinned) preview,
              Expanded(
                child: CustomScrollView(
                  slivers: [
                    if (widget.preview && !pinned) SliverToBoxAdapter(child: preview),
                    WeatherSettingsControls(phase: _phase, onPhaseChanged: (phase) => setState(() => _phase = phase)),
                    SliverToBoxAdapter(child: SizedBox(height: Look.groupGap + MediaQuery.paddingOf(context).bottom)),
                  ],
                ),
              ),
            ],
          );
        },
      ),
    ),
  );
}
