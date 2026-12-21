//! Edit commands are shared by the app menu, window menu and keyboard bindings.
use super::*;
use crate::{
    i18n::{self, Key},
    mergeview::Resolution,
    textops::ConvertMode,
};
use gpui_kit::component::input;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Command {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Delete,
    SelectAll,
    Align,
    ClearAlignment,
    Isolate,
    Replace,
    ReplaceRule,
    ClearReplaceRules,
    CopyBlock(usize),
    CopyLine(usize),
    Indent,
    Outdent,
    SelectSelection,
    CompareClipboard,
    Convert(ConvertMode),
    Resolve(Resolution, bool),
    GoToConflict,
    ToggleConflict,
    RestoreOutput,
    Expand,
    Collapse,
    Files,
    Newer(Option<usize>),
    Orphans(Option<usize>),
    Invert,
    Refresh,
    FullRefresh,
    CellCopy(usize),
    Modify,
    DeleteRow,
    DeleteColumn,
    InsertRow(bool),
    InsertColumn(bool),
    Sort,
}

#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = bcr, no_json)]
pub(super) struct EditAction(pub Command);

// AppKit validates a menu item again when it opens. Use a separate action
// without a handler so it cannot re-enable an unavailable edit command.
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = bcr, no_json)]
pub(super) struct DisabledEditAction(pub Command);

use Command::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Item {
    Command(&'static str, Command, bool),
    Group(&'static str, Vec<Item>),
    Separator,
}

pub(super) fn items(kind: Option<Kind>, enabled: impl Fn(Command) -> bool) -> Vec<Item> {
    use Item::{Group, Separator};
    let command = |key, action| Item::Command(i18n::t(key), action, enabled(action));
    let label = |text, action| Item::Command(tr(text), action, enabled(action));
    let undo = || [command(Key::MenuUndo, Undo), command(Key::MenuRedo, Redo)];
    let clipboard = || {
        [
            command(Key::MenuCut, Cut),
            command(Key::MenuCopy, Copy),
            command(Key::MenuPaste, Paste),
        ]
    };
    let select = || command(Key::MenuSelectAll, SelectAll);
    let selection = || label("选择差异块", SelectSelection);
    let compare_selection = || command(Key::MenuSelectionToClipboard, CompareClipboard);
    let side_group = |key, build: fn(Option<usize>) -> Command| {
        Group(
            i18n::t(key),
            vec![
                command(Key::SideLeft, build(Some(0))),
                command(Key::SideRight, build(Some(1))),
                label("两侧", build(None)),
            ],
        )
    };
    let conversion = || {
        Group(
            i18n::t(Key::ConvertFile),
            vec![
                command(Key::ConvertTrim, Convert(ConvertMode::Trim)),
                label("前导空格转制表符", Convert(ConvertMode::SpacesToTabs)),
                command(Key::ConvertTabs, Convert(ConvertMode::TabsToSpaces)),
                Group(
                    tr("行尾格式"),
                    vec![
                        label("Windows (CRLF)", Convert(ConvertMode::ToCrlf)),
                        label("Unix (LF)", Convert(ConvertMode::ToLf)),
                        label("经典 Mac (CR)", Convert(ConvertMode::ToCr)),
                    ],
                ),
            ],
        )
    };
    let blocks = || {
        [
            command(Key::CopyToLeft, CopyBlock(0)),
            command(Key::CopyToRight, CopyBlock(1)),
        ]
    };
    let mut entries = Vec::new();
    if kind != Some(Kind::Dir) {
        entries.extend(undo());
        entries.push(Separator);
    }
    match kind {
        Some(Kind::Dir | Kind::Sync | Kind::FolderMerge) => {
            if kind != Some(Kind::Dir) {
                entries.extend(clipboard());
                entries.push(Separator);
            }
            entries.extend([
                command(Key::MenuExpandAll, Expand),
                command(Key::MenuCollapseAll, Collapse),
                Separator,
                select(),
            ]);
            if kind != Some(Kind::Sync) {
                entries.push(label("选择所有文件", Files));
                entries.push(side_group(Key::MenuSelectNewer, Newer));
                entries.push(side_group(Key::MenuSelectOrphans, Orphans));
            }
            entries.extend([
                command(Key::MenuInvertSelection, Invert),
                Separator,
                command(Key::Refresh, Refresh),
                label("完全刷新", FullRefresh),
            ]);
        }
        Some(Kind::Diff | Kind::Edit) => {
            if kind == Some(Kind::Diff) {
                entries.extend([
                    command(Key::MenuAlign, Align),
                    label("清除手动对齐", ClearAlignment),
                    label("隔离差异", Isolate),
                    Group(
                        tr("替换"),
                        vec![
                            label("添加替换规则…", ReplaceRule),
                            label("清除替换规则", ClearReplaceRules),
                            command(Key::MenuReplace, Replace),
                        ],
                    ),
                ]);
                entries.extend(blocks());
                entries.extend([
                    label("将当前行复制到左侧", CopyLine(0)),
                    label("将当前行复制到右侧", CopyLine(1)),
                    Separator,
                ]);
            }
            entries.extend([
                command(Key::MenuIndentIncrease, Indent),
                command(Key::MenuIndentDecrease, Outdent),
                Separator,
            ]);
            entries.extend(clipboard());
            entries.extend([command(Key::MenuDelete, Delete), Separator, select()]);
            if kind == Some(Kind::Diff) {
                entries.extend([selection(), compare_selection()]);
            }
            entries.extend([Separator, conversion()]);
        }
        Some(Kind::Merge) => {
            entries.extend([
                command(Key::MenuAlign, Align),
                label("清除手动对齐", ClearAlignment),
                label("在新标签比较选区", Isolate),
                label("标记或清除冲突", ToggleConflict),
                label("恢复自动合并结果", RestoreOutput),
                label("下一处冲突", GoToConflict),
                Separator,
            ]);
            entries.extend([
                command(Key::MenuTakeLeft, Resolve(Resolution::Left, false)),
                command(Key::MenuTakeCenter, Resolve(Resolution::Base, false)),
                command(Key::MenuTakeRight, Resolve(Resolution::Right, false)),
                command(
                    Key::MenuTakeLeftThenRight,
                    Resolve(Resolution::LeftThenRight, false),
                ),
                command(
                    Key::MenuTakeRightThenLeft,
                    Resolve(Resolution::RightThenLeft, false),
                ),
                Separator,
                command(Key::MenuTakeLeftLine, Resolve(Resolution::Left, true)),
                command(Key::MenuTakeCenterLine, Resolve(Resolution::Base, true)),
                command(Key::MenuTakeRightLine, Resolve(Resolution::Right, true)),
                Separator,
            ]);
            entries.extend(clipboard());
            entries.extend([Separator, select(), selection(), compare_selection()]);
        }
        Some(Kind::Csv | Kind::Hex) => {
            let table = kind == Some(Kind::Csv);
            if table {
                entries.extend([
                    command(Key::MenuAlign, Align),
                    label("清除手动对齐", ClearAlignment),
                ]);
            }
            entries.extend(blocks());
            if table {
                entries.extend([
                    label("复制单元格到左侧", CellCopy(0)),
                    label("复制单元格到右侧", CellCopy(1)),
                ]);
            }
            entries.push(Separator);
            entries.extend(clipboard());
            entries.push(command(Key::MenuDelete, Delete));
            if table {
                entries.extend([
                    command(Key::CsvDeleteRow, DeleteRow),
                    command(Key::CsvDeleteCol, DeleteColumn),
                    Separator,
                    label("在前面插入行", InsertRow(false)),
                    label("在后面插入行", InsertRow(true)),
                    label("在前面插入列", InsertColumn(false)),
                    label("在后面插入列", InsertColumn(true)),
                    command(Key::CsvEditCell, Modify),
                    command(Key::MenuSort, Sort),
                ]);
            }
            entries.extend([Separator, select()]);
        }
        _ => {
            entries.extend(clipboard());
            entries.push(Separator);
            entries.push(select());
            if kind == Some(Kind::Patch) {
                entries.push(selection());
            }
        }
    }
    entries
}

pub(super) fn input_action(command: Command) -> Option<Box<dyn Action>> {
    Some(match command {
        Undo => Box::new(input::Undo),
        Redo => Box::new(input::Redo),
        Cut => Box::new(input::Cut),
        Copy => Box::new(input::Copy),
        Paste => Box::new(input::Paste),
        Delete => Box::new(input::Delete),
        SelectAll => Box::new(input::SelectAll),
        Indent => Box::new(input::Indent),
        Outdent => Box::new(input::Outdent),
        _ => return None,
    })
}

fn menu_action(command: Command) -> Box<dyn Action> {
    // Standard commands use the focused editor. Indent uses the view-scoped shortcut.
    if !matches!(command, Indent | Outdent) {
        if let Some(action) = input_action(command) {
            return action;
        }
    }
    Box::new(EditAction(command))
}

impl Item {
    fn menu_item(&self, native: bool) -> MenuItem {
        match self {
            Self::Command(name, cmd, enabled) => MenuItem::Action {
                name: (*name).into(),
                action: if native && !enabled {
                    Box::new(DisabledEditAction(*cmd))
                } else {
                    menu_action(*cmd)
                },
                os_action: None,
                checked: false,
                disabled: !*enabled,
            },
            Self::Group(name, items) => MenuItem::submenu(
                Menu::new(*name).items(items.iter().map(|item| item.menu_item(native))),
            ),
            Self::Separator => MenuItem::separator(),
        }
    }
}

fn edit_group(items: &[Item], native: bool) -> Menu {
    Menu::new(tr("编辑")).items(items.iter().map(|item| item.menu_item(native)))
}

#[derive(Default)]
struct MenuState {
    language: Option<i18n::Lang>,
    items: Vec<Item>,
}
impl Global for MenuState {}

pub(super) fn sync_native(entries: Vec<Item>, cx: &mut App) {
    let lang = i18n::current();
    let state = cx.default_global::<MenuState>();
    if state.language == Some(lang) && state.items == entries {
        return;
    }
    state.language = Some(lang);
    state.items = entries;
    let edit = edit_group(&state.items, true);
    cx.set_menus(app_menus(edit));
}

pub(super) fn shortcuts(cx: &mut App) {
    let mac = cx.platform_info().is_mac();
    let primary = if mac { "cmd" } else { "ctrl" };
    let bind = |key: &str, action, context: Option<&str>| {
        KeyBinding::load(
            &if key.starts_with("ctrl-") || key == "delete" {
                key.to_owned()
            } else {
                format!("{primary}-{key}")
            },
            action,
            context.map(|context| {
                std::rc::Rc::new(KeyBindingContextPredicate::parse(context).unwrap())
            }),
            false,
            None,
            cx,
        )
        .expect("valid edit shortcut")
    };
    // Retain the key equivalents on gray menu entries without installing a
    // second active key binding in any editor context.
    let disabled = |key, cmd| {
        bind(
            key,
            Box::new(DisabledEditAction(cmd)),
            Some("BcrDisabledEditMenu"),
        )
    };
    let mut bindings = Vec::new();
    for (kind, commands) in [
        (
            "TextDiff",
            vec![
                ("alt-a", Align),
                ("alt-i", Isolate),
                ("shift-f", Replace),
                ("ctrl-shift-left", CopyBlock(0)),
                ("ctrl-shift-right", CopyBlock(1)),
                ("alt-left", CopyLine(0)),
                ("alt-right", CopyLine(1)),
                ("d", SelectSelection),
                ("shift-d", CompareClipboard),
            ],
        ),
        ("TextEdit", vec![]),
        (
            "Hex",
            vec![
                ("ctrl-shift-left", CopyBlock(0)),
                ("ctrl-shift-right", CopyBlock(1)),
            ],
        ),
        (
            "TextMerge",
            vec![
                ("alt-a", Align),
                ("shift-right", Resolve(Resolution::Right, false)),
                ("shift-left", Resolve(Resolution::Left, false)),
                ("shift-down", Resolve(Resolution::Base, false)),
                ("alt-left", Resolve(Resolution::Left, true)),
                ("alt-right", Resolve(Resolution::Right, true)),
                ("alt-down", Resolve(Resolution::Base, true)),
                ("b", Resolve(Resolution::LeftThenRight, false)),
                ("shift-b", Resolve(Resolution::RightThenLeft, false)),
                ("d", SelectSelection),
                ("shift-d", CompareClipboard),
            ],
        ),
        (
            "FileGrid",
            vec![("shift-a", Files), ("shift-r", FullRefresh), ("r", Refresh)],
        ),
        (
            "Table",
            vec![
                ("alt-a", Align),
                ("ctrl-shift-left", CopyBlock(0)),
                ("ctrl-shift-right", CopyBlock(1)),
                ("alt-left", CellCopy(0)),
                ("alt-right", CellCopy(1)),
                ("alt-enter", InsertRow(true)),
                ("alt-shift-enter", InsertRow(false)),
                ("shift-enter", Modify),
            ],
        ),
    ] {
        for (key, cmd) in commands {
            bindings.push(bind(key, Box::new(EditAction(cmd)), Some(kind)));
            bindings.push(disabled(key, cmd));
        }
    }
    for (key, cmd) in [("]", Indent), ("[", Outdent)] {
        for kind in ["TextDiff", "TextEdit"] {
            bindings.push(bind(key, Box::new(EditAction(cmd)), Some(kind)));
            bindings.push(disabled(key, cmd));
        }
    }
    // The Input bindings handle a focused editor. These also reach the active
    // comparison when focus is on the page or elsewhere in the window.
    for (key, cmd) in [("z", Undo), ("shift-z", Redo)] {
        bindings.push(bind(key, menu_action(cmd), None));
    }
    if !mac {
        bindings.push(bind("y", menu_action(Redo), None));
    }
    for (key, cmd) in [
        ("z", Undo),
        ("shift-z", Redo),
        ("x", Cut),
        ("c", Copy),
        ("v", Paste),
        ("a", SelectAll),
        ("delete", Delete),
    ] {
        bindings.push(disabled(key, cmd));
    }
    cx.bind_keys(bindings);
}

pub(super) fn window_menu_bar(cx: &Context<Desktop>) -> impl IntoElement {
    use gpui_kit::component::{
        button::{Button, ButtonVariants},
        menu::DropdownMenu,
    };
    let desktop = cx.weak_entity();
    let edit_name = tr("编辑");
    div()
        .id("application-menu-bar")
        .role(Role::MenuBar)
        .flex()
        .items_center()
        .flex_shrink_0()
        .overflow_x_scroll()
        .h(px(30.))
        .px_2()
        .bg(chrome(cx))
        .border_b_1()
        .border_color(cx.theme().border)
        .children(
            app_menus(Menu::new(edit_name))
                .into_iter()
                .map(move |entry| {
                    let entry = entry.owned();
                    let is_edit = entry.name == edit_name;
                    let desktop = desktop.clone();
                    Button::new(SharedString::from(format!(
                        "application-menu:{}",
                        entry.name
                    )))
                    .ghost()
                    .small()
                    .label(entry.name.clone())
                    .dropdown_menu(move |menu, w, cx| {
                        let Some(desktop) = desktop.upgrade() else {
                            return menu;
                        };
                        let desktop = desktop.read(cx);
                        let page = desktop.active.map(|i| desktop.tabs[i].read(cx));
                        let focus = match page {
                            Some(page)
                                if !page.focus.contains_focused(w, cx)
                                    && !(is_edit && desktop.session_name_focused(w, cx)) =>
                            {
                                page.focus.clone()
                            }
                            _ => w.focused(cx).unwrap_or_else(|| desktop.focus.clone()),
                        };
                        let entries = if is_edit {
                            edit_group(&desktop.edit_items(page, w, cx), false)
                                .owned()
                                .items
                        } else {
                            entry.items.clone()
                        };
                        popup_items(menu.action_context(focus.clone()), entries, &focus, w, cx)
                    })
                }),
        )
}

fn popup_items(
    mut menu: gpui_kit::component::menu::PopupMenu,
    entries: Vec<OwnedMenuItem>,
    focus: &FocusHandle,
    w: &mut Window,
    cx: &mut Context<gpui_kit::component::menu::PopupMenu>,
) -> gpui_kit::component::menu::PopupMenu {
    use gpui_kit::component::menu::PopupMenuItem;
    for entry in entries {
        menu = match entry {
            OwnedMenuItem::Separator => menu.separator(),
            OwnedMenuItem::Submenu(group) => {
                let focus = focus.clone();
                menu.submenu(group.name, w, cx, move |submenu, w, cx| {
                    popup_items(submenu, group.items.clone(), &focus, w, cx)
                })
            }
            OwnedMenuItem::Action {
                name,
                action,
                disabled,
                checked,
                ..
            } => {
                let available = w.is_action_available_in(action.as_ref(), focus, cx);
                menu.item(
                    PopupMenuItem::new(name)
                        .disabled(disabled || !available)
                        .checked(checked)
                        .action(action),
                )
            }
            OwnedMenuItem::SystemMenu(_) => menu,
        };
    }
    menu
}
