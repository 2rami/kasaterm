//! 「캐릭터」·「캐릭터 테마」의 AppKit 폼 — wgpu `paint_students`(목록)·`paint_themes` 와 같은 행·값·동작이다.
//! 캐릭터 한 명을 고치는 화면은 모션 그림 칸·움직이는 미리보기·끌어 놓기가 있어 wgpu 로 둔다(`None`).

use super::appkit_art::face;
use super::*;
use crate::macos_ui::settings::{Button, Choice, Control, Group, Page, Row, RowArt};

fn roster_key(id: &str) -> &str {
    if id.is_empty() { kasa_characters::character::BASE_THEME_KEY } else { id }
}

pub(super) fn students_page(s: &Snapshot) -> Option<Page> {
    if s.student_selected.is_some() {
        return None;
    }
    let mut groups = Vec::new();
    if let Some(theme) = s.themes.iter().find(|row| row.id == s.character_theme) {
        let key = roster_key(&theme.id);
        let student = s.theme_rosters.get(key)
            .and_then(|roster| roster.iter().find(|c| character_choice_selected(s, key, &c.name)).or_else(|| roster.first()));
        if let Some(student) = student {
            groups.push(Group::new(None)
                .row(Row::new("", "", Some(Control::Picture { art: face(&theme.id, &student.slug), height: 120.0 })))
                .row(Row::new(student.name.clone(), theme.label.clone(), None)));
        }
    }
    groups.push(Group::new(None)
        .row(Row::new("부를 이름", "", Some(Control::Field {
            field: SettingsInput::CharacterUserName,
            value: s.character_user_name.clone(),
            placeholder: String::new(),
        })))
        .footer("새로 시작하는 캐릭터가 이 이름으로 불러요. 비워 두면 테마의 기본 호칭을 써요."));

    let appearance = theme::character_appearance();
    let mut setup = Group::new(None)
        .row(Row::new("캐릭터 외형", "", Some(Control::Switch { on: appearance, toggle: SettingsAction::ToggleCharacterAppearance })))
        .row(Row::new("캐릭터 페르소나", "", Some(Control::Switch { on: s.claude_persona, toggle: SettingsAction::ToggleClaudePersona })));
    if s.first_run {
        let tiles = s.themes.iter().map(|row| {
            let art = row.faces.first().map_or_else(|| super::appkit_art::svg("settings-characters"), |(slug, _)| face(&row.id, slug));
            (Choice::new(row.label.clone(), s.character_theme == row.id, SettingsAction::SelectTheme(row.id.clone())), art)
        }).collect();
        setup.push(Row::new("", "", Some(Control::Tiles(tiles))));
    } else {
        let current = s.themes.iter().find(|row| row.id == s.character_theme).map_or("기본 캐릭터", |row| row.label.as_str());
        setup.push(Row::new("캐릭터 테마", current, Some(Control::Buttons(vec![
            Button::target("테마 관리", Target::Category(SettingsCat::Theme)),
        ]))));
    }
    groups.push(setup.footer("외형은 바로 바뀌고, 페르소나(말투)는 새로 시작하는 에이전트부터 적용돼요."));

    let open = s.disclosures.contains("characters");
    groups.push(Group::new(None).row(Row::new("세부 캐릭터 · 사용할 캐릭터와 개별 편집", "", Some(Control::Buttons(vec![
        Button::target(if open { "접기" } else { "펼치기" }, Target::Disclosure("characters")),
    ])))));
    if open {
        groups.extend(character_picks(s));
    }
    Some(Page { note: None, groups })
}

/// 「사용할 캐릭터」 — 테마마다 얼굴 타일(여러 명 고르기)과 고칠 캐릭터 목록.
fn character_picks(s: &Snapshot) -> Vec<Group> {
    let fallback = !s.ordered_picks.iter().any(|(key, names)| s.theme_rosters.get(key)
        .is_some_and(|roster| roster.iter().any(|character| names.contains(&character.name))));
    let mut head = Group::new(Some("사용할 캐릭터"))
        .row(Row::new("", "새 대화에 쓸 캐릭터예요. 앱 테마와 따로 고르고, 이름·그림이 겹치면 새로 고른 쪽을 써요.", None));
    if fallback {
        head.push(Row::new("", "고른 캐릭터가 없으면 기본 명단을 써요.", None));
    }
    let mut groups = vec![head];
    for row in s.themes.iter() {
        let key = roster_key(&row.id);
        let Some(roster) = s.theme_rosters.get(key).filter(|roster| !roster.is_empty()) else { continue };
        let tiles = roster.iter().map(|character| {
            let on = character_choice_selected(s, key, &character.name);
            (Choice::new(character.name.clone(), on, SettingsAction::CharacterPick(key.to_string(), character.name.clone(), !on)), face(&row.id, &character.slug))
        }).collect();
        let edit = roster.iter()
            .map(|character| Button::new(character.name.clone(), SettingsAction::SelectStudentInTheme(row.id.clone(), character.name.clone())))
            .collect();
        groups.push(Group::new(Some(&row.label))
            .row(Row::new("", "", Some(Control::Tiles(tiles))))
            .row(Row::new("캐릭터 편집", "", Some(Control::Menu { title: "편집할 캐릭터".into(), items: edit }))));
    }
    groups
}

pub(super) fn themes_page(s: &Snapshot) -> Page {
    let mut list = Group::new(Some("캐릭터 테마"));
    for row in s.themes.iter() {
        let current = s.character_theme == row.id;
        let mut hint = format!("캐릭터 {}명", row.count);
        let mut buttons = Vec::new();
        if !current {
            buttons.push(Button::new("사용", SettingsAction::SelectTheme(row.id.clone())));
        }
        buttons.push(Button::new("테마 캐릭터 보기", SettingsAction::InspectTheme(row.id.clone())).symbol("person.2"));
        if row.id.is_empty() {
            // 번들 테마는 폴더가 없어 이름 바꾸기·열기·지우기가 없는 동작이다 — 왜 없는지를 적는다.
            hint = format!("{hint} · {}", crate::native_strings::text("기본"));
        } else {
            buttons.push(Button::new("테마 이름 바꾸기", SettingsAction::FocusThemeLabel(row.id.clone())).symbol("pencil"));
            buttons.push(Button::new("테마 폴더 열기", SettingsAction::OpenThemeDir(row.id.clone())).symbol("folder"));
            buttons.push(Button::new("테마 삭제", SettingsAction::DeleteTheme(row.id.clone())).symbol("trash").destructive());
        }
        let label = if current { format!("{} · {}", row.label, crate::native_strings::text("사용 중")) } else { row.label.clone() };
        let mut line = Row::new(label, hint, Some(Control::Buttons(buttons)));
        if let Some((slug, _)) = row.faces.first() {
            line = line.icon(RowArt::new(face(&row.id, slug), 32.0).round());
        }
        list.push(line);
    }
    if let Some((id, label)) = s.theme_label_edit.as_ref() {
        list.push(Row::new(format!("{id} 이름"), "", Some(Control::Field {
            field: SettingsInput::ThemeLabel,
            value: label.clone(),
            placeholder: String::new(),
        })));
    }
    let mut groups = vec![list];
    if let Some(id) = s.inspected_theme.as_deref() {
        let key = roster_key(id);
        let label = s.themes.iter().find(|row| row.id == id).map_or(key, |row| row.label.as_str());
        let roster = s.theme_rosters.get(key).cloned().unwrap_or_default();
        let tiles = roster.iter().map(|character| {
            let on = character_choice_selected(s, key, &character.name);
            (Choice::new(character.name.clone(), on, SettingsAction::CharacterPick(key.to_string(), character.name.clone(), !on)), face(id, &character.slug))
        }).collect();
        groups.push(Group::new(Some(&format!("{label} 명단")))
            .row(Row::new("", "다른 명단과 함께 쓸 캐릭터를 골라요", Some(Control::Buttons(vec![
                Button::new("전부 고르기", SettingsAction::ThemePickAll(key.to_string(), true)),
                Button::new("선택 해제", SettingsAction::ThemePickAll(key.to_string(), false)),
            ]))))
            .row(Row::new("", "", Some(Control::Tiles(tiles)))));
    }
    groups.push(Group::new(None)
        .row(Row::new("", "", Some(Control::Buttons(vec![
            Button::new("현재 테마 복제", SettingsAction::ExportTheme).primary(),
            Button::new("목록 새로고침", SettingsAction::RefreshStudentAssets),
        ]))))
        .footer("ZIP 테마 파일을 이 창 아무 곳에나 끌어다 놓으면 가져와요."));
    Page { note: None, groups }
}
