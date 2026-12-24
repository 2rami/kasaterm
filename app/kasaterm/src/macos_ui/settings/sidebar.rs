//! 설정 사이드바의 쪽 목록 — source list 모양의 NSTableView. 묶음 사이는 고를 수 없는 빈 줄(틈)이고,
//! 쪽 줄은 색 판 위 흰 SF Symbol 과 이름이다. 무엇을 보일지는 wgpu 설정과 같은
//! `native_settings::matching_categories`·`SettingsCat::opens_group` 이 정한다.

use std::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{define_class, msg_send, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBox, NSBoxType, NSColor, NSControlTextEditingDelegate, NSFont, NSImage, NSImageView, NSTableView, NSTableViewDataSource,
    NSTableViewDelegate, NSTextField, NSTitlePosition, NSView,
};
use objc2_foundation::{NSIndexSet, NSInteger, NSNotification, NSRect, NSSize, NSPoint, NSString};

use crate::SettingsCat;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Line {
    Gap,
    Page(SettingsCat),
    Empty,
}

pub(crate) struct State {
    lines: RefCell<Vec<Line>>,
    /// 코드가 고른 줄을 사람이 고른 것으로 착각하지 않게 막는다.
    quiet: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject 는 서브클래싱 제약이 없고, Source 는 Drop 을 구현하지 않는다.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "KasatermSettingsSidebarSource"]
    #[ivars = State]
    pub(crate) struct Source;

    unsafe impl NSObjectProtocol for Source {}

    unsafe impl NSTableViewDataSource for Source {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _table: &NSTableView) -> NSInteger {
            self.ivars().lines.borrow().len() as NSInteger
        }
    }

    unsafe impl NSControlTextEditingDelegate for Source {}

    unsafe impl NSTableViewDelegate for Source {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, table: &NSTableView, _column: Option<&objc2_app_kit::NSTableColumn>, row: NSInteger) -> Option<Retained<NSView>> {
            self.cell(table, row)
        }

        #[unsafe(method(tableView:shouldSelectRow:))]
        fn selectable(&self, _table: &NSTableView, row: NSInteger) -> bool {
            matches!(self.ivars().lines.borrow().get(row as usize), Some(Line::Page(_)))
        }

        #[unsafe(method(tableView:heightOfRow:))]
        fn height(&self, _table: &NSTableView, row: NSInteger) -> f64 {
            match self.ivars().lines.borrow().get(row as usize) {
                Some(Line::Gap) => 8.0,
                _ => 30.0,
            }
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, notification: &NSNotification) {
            if self.ivars().quiet.get() {
                return;
            }
            let Some(table) = notification.object().and_then(|object| object.downcast::<NSTableView>().ok()) else {
                return;
            };
            if let Some(Line::Page(cat)) = self.ivars().lines.borrow().get(table.selectedRow() as usize) {
                super::post(super::TAG_SELECT, crate::macos_ui::bus::Kind::Item(cat.web_key().to_owned()));
            }
        }
    }
);

impl Source {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(State { lines: RefCell::new(Vec::new()), quiet: Cell::new(false) });
        unsafe { msg_send![super(this), init] }
    }

    fn cell(&self, table: &NSTableView, row: NSInteger) -> Option<Retained<NSView>> {
        let line = self.ivars().lines.borrow().get(row as usize).cloned()?;
        let mtm = MainThreadMarker::from(table);
        Some(match line {
            Line::Gap => NSView::new(mtm),
            Line::Page(cat) => page_cell(mtm, cat),
            Line::Empty => empty_cell(mtm),
        })
    }

    pub(crate) fn install(&self, table: &NSTableView) {
        // SAFETY: 껍데기가 표보다 오래 이 출처를 쥐고, 놓기 전에 표에서 끊는다(`Shell` 의 Drop).
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
        }
    }

    pub(crate) fn row_of(&self, cat: SettingsCat) -> Option<usize> {
        self.ivars().lines.borrow().iter().position(|line| *line == Line::Page(cat))
    }

    pub(crate) fn first_page(&self) -> Option<SettingsCat> {
        self.ivars().lines.borrow().iter().find_map(|line| match line {
            Line::Page(cat) => Some(*cat),
            _ => None,
        })
    }

    /// 줄을 바꾸고(바뀌었을 때만 다시 읽힌다) `active` 줄을 고른 상태로 둔다.
    pub(crate) fn show(&self, table: &NSTableView, lines: Vec<Line>, active: SettingsCat) {
        let state = self.ivars();
        state.quiet.set(true);
        if *state.lines.borrow() != lines {
            *state.lines.borrow_mut() = lines;
            table.reloadData();
        }
        let row = state.lines.borrow().iter().position(|line| *line == Line::Page(active));
        match row {
            Some(row) if table.selectedRow() != row as NSInteger => {
                table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
                table.scrollRowToVisible(row as NSInteger);
            }
            None if table.selectedRow() >= 0 => unsafe { table.deselectAll(None) },
            _ => {}
        }
        state.quiet.set(false);
    }
}

/// 쪽마다 SF Symbol 과 시스템 색. 색은 지금 옆 목록의 색 갈래(`native_settings::category_tile`)를 시스템 색으로 옮긴 것이다 —
/// AppKit 부품은 사용자 팔레트로 칠하지 않는다(design.md B).
fn symbol(cat: SettingsCat) -> (&'static str, Retained<NSColor>) {
    match cat {
        SettingsCat::Appearance => ("umbrella.fill", NSColor::systemIndigoColor()),
        SettingsCat::Terminal | SettingsCat::Shell => ("apple.terminal.fill", NSColor::systemGreenColor()),
        SettingsCat::Shortcuts => ("keyboard.fill", NSColor::systemGrayColor()),
        SettingsCat::WindowPanes => ("rectangle.split.2x1.fill", NSColor::systemTealColor()),
        SettingsCat::Weather => ("cloud.rain.fill", NSColor::systemBlueColor()),
        SettingsCat::Statusbar => ("rectangle.bottomthird.inset.filled", NSColor::systemCyanColor()),
        SettingsCat::Claude => ("chevron.left.forwardslash.chevron.right", NSColor::systemOrangeColor()),
        SettingsCat::Students => ("face.smiling.inverse", NSColor::systemPinkColor()),
        SettingsCat::Theme => ("theatermasks.fill", NSColor::systemPinkColor()),
        SettingsCat::Accounts => ("person.text.rectangle.fill", NSColor::systemBlueColor()),
        SettingsCat::Machines => ("laptopcomputer.and.iphone", NSColor::systemPurpleColor()),
        SettingsCat::General => ("gearshape.fill", NSColor::systemGrayColor()),
        SettingsCat::Notifications => ("bell.badge.fill", NSColor::systemYellowColor()),
        SettingsCat::Feedback => ("exclamationmark.bubble.fill", NSColor::systemRedColor()),
    }
}

fn empty_cell(mtm: MainThreadMarker) -> Retained<NSView> {
    let cell = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, NSSize::new(200.0, 30.0)));
    let label = NSTextField::labelWithString(&NSString::from_str(&crate::native_strings::text("검색 결과 없음")), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(12.0)));
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    cell.addSubview(&label);
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    label.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 8.0).setActive(true);
    label.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()).setActive(true);
    cell
}

fn page_cell(mtm: MainThreadMarker, cat: SettingsCat) -> Retained<NSView> {
    let cell = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, NSSize::new(200.0, 30.0)));
    let (name, color) = symbol(cat);
    let tile = NSBox::new(mtm);
    tile.setBoxType(NSBoxType::Custom);
    tile.setTitlePosition(NSTitlePosition::NoTitle);
    tile.setBorderWidth(0.0);
    tile.setCornerRadius(5.0);
    tile.setFillColor(&color);
    tile.setContentViewMargins(NSSize::new(0.0, 0.0));
    tile.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&tile);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)
        .or_else(|| NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("gearshape.fill"), None));
    if let (Some(image), Some(content)) = (image, tile.contentView()) {
        let glyph = NSImageView::imageViewWithImage(&image, mtm);
        glyph.setContentTintColor(Some(&NSColor::whiteColor()));
        glyph.setSymbolConfiguration(Some(&objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
            11.0,
            unsafe { objc2_app_kit::NSFontWeightSemibold },
        )));
        glyph.setTranslatesAutoresizingMaskIntoConstraints(false);
        content.addSubview(&glyph);
        glyph.centerXAnchor().constraintEqualToAnchor(&content.centerXAnchor()).setActive(true);
        glyph.centerYAnchor().constraintEqualToAnchor(&content.centerYAnchor()).setActive(true);
    }
    let title = crate::native_settings::category_title(cat);
    let label = NSTextField::labelWithString(&NSString::from_str(&crate::native_strings::text(title)), mtm);
    label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    label.setTranslatesAutoresizingMaskIntoConstraints(false);
    cell.addSubview(&label);
    tile.widthAnchor().constraintEqualToConstant(20.0).setActive(true);
    tile.heightAnchor().constraintEqualToConstant(20.0).setActive(true);
    tile.leadingAnchor().constraintEqualToAnchor_constant(&cell.leadingAnchor(), 4.0).setActive(true);
    tile.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()).setActive(true);
    label.leadingAnchor().constraintEqualToAnchor_constant(&tile.trailingAnchor(), 8.0).setActive(true);
    label.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()).setActive(true);
    cell.trailingAnchor().constraintGreaterThanOrEqualToAnchor_constant(&label.trailingAnchor(), 4.0).setActive(true);
    cell
}
