//! 「캐릭터」·「캐릭터 테마」의 AppKit 폼 — wgpu `paint_students`(목록)·`paint_themes` 와 같은 행·값·동작이다.
//! 캐릭터 한 명을 고치는 화면은 모션 그림 칸·움직이는 미리보기·끌어 놓기가 있어 wgpu 로 둔다(`None`).

use super::appkit_art::{face, umbrella};
use super::*;
use crate::macos_ui::settings::{Button, Choice, Control, Group, Member, Page, Row, RowArt};

fn roster_key(id: &str) -> &str {
    if id.is_empty() { kasa_characters::character::BASE_THEME_KEY } else { id }
}

pub(super) fn students_page(s: &Snapshot) -> Option<Page> {
    if s.student_selected.is_some() {
        return None;
    }
    let on = theme::character_appearance();
    let mut modes = vec![(Choice::new("기본", !on, SettingsAction::CharacterMode(false)), umbrella())];
    if let Some((theme, slug)) = mode_face(s) {
        modes.push((Choice::new("캐릭터", on, SettingsAction::CharacterMode(true)), face(theme, slug)));
    }
    let mut groups = vec![Group::new(None).row(Row::new("", "", Some(Control::Tiles(modes))))];
    if !on {
        return Some(Page { note: None, groups });
    }
    groups.push(Group::new(None)
        .row(Row::new("부를 이름", "", Some(Control::Field {
            field: SettingsInput::CharacterUserName,
            value: s.character_user_name.clone(),
            placeholder: String::new(),
        })))
        .row(Row::new("말투도 캐릭터처럼", "", Some(Control::Switch { on: s.claude_persona, toggle: SettingsAction::ToggleClaudePersona }))
            .info("부를 이름과 말투는 새로 시작하는 에이전트부터 적용돼요. 이름을 비우면 테마의 기본 호칭을 써요.")));
    for (index, row) in s.themes.iter().enumerate() {
        let key = roster_key(&row.id);
        let Some(roster) = s.theme_rosters.get(key).filter(|roster| !roster.is_empty()) else { continue };
        let members = roster.iter().map(|character| {
            let on = character_choice_selected(s, key, &character.name);
            Member {
                name: character.name.clone(),
                art: face(&row.id, &character.slug),
                on,
                pick: SettingsAction::CharacterPick(key.to_string(), character.name.clone(), !on),
                edit: SettingsAction::SelectStudentInTheme(row.id.clone(), character.name.clone()),
            }
        }).collect();
        let group = Group::new(Some(roster_title(row))).row(Row::new("", "", Some(Control::Roster(members))));
        groups.push(if index == 0 { group.info(ROSTER_NOTE) } else { group });
    }
    groups.push(Group::new(None).row(Row::new("", "", Some(Control::Buttons(vec![
        Button::target("테마 관리", Target::Category(SettingsCat::Theme)),
    ])))));
    Some(Page { note: None, groups })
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
            .row(Row::new("", "", Some(Control::Buttons(vec![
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
