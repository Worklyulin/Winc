//! 编辑器终端：移动时保留会话，复用文件标签的拖放和窗格，并可移回面板。

use super::*;
use crate::app::terminal::{HeaderHit, TermTab};
use crate::app::workspace::panes::TabDrop;
use winc_editor::panes::Axis;
use winc_pty::protocol::{Event, FromHelper, Line};

fn terminal_app(name: &str) -> (App, PathBuf, DocumentId) {
    let dir = sample_folder(name);
    let mut app = app_with(&dir.join("short.rs"), false);
    let file = app.editor.active().unwrap().id;
    app.config.terminal_enabled = Some(true);
    app.terminal.open = true;
    app.terminal.height = crate::app::terminal::DEFAULT_HEIGHT;
    app.relayout();
    let mut tab = TermTab::new(1, app.terminal_size());
    tab.name = "session".into();
    tab.rows[0] = Line {
        text: "retained output".into(),
        ..Line::default()
    };
    app.terminal.tabs.push(tab);
    app.focus = Focus::Terminal;
    paint(&mut app);
    (app, dir, file)
}

fn editor_tab(app: &App, document: DocumentId) -> Rect {
    app.hits
        .tabs
        .iter()
        .find(|hit| {
            app.editor
                .documents
                .get(hit.index)
                .is_some_and(|doc| doc.id == document)
        })
        .unwrap()
        .tab
}

fn drag(app: &mut App, from: Rect, to: (f32, f32)) {
    let start = (from.x + 12.0, from.y + from.h / 2.0);
    app.pointer.last_click = None;
    app.on_mouse_move(start.0, start.1);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(to.0, to.1);
    paint(app);
    app.on_mouse_up(MouseButton::Left);
    paint(app);
}

#[test]
fn terminal_editor_move_keeps_output_scrollback_and_split_layout() {
    let (mut app, dir, file) = terminal_app("terminal-editor-move");
    let size = app.terminal_size();
    crate::app::terminal::insert_pane(&mut app.terminal.tabs, 0, TermTab::new(2, size));
    app.terminal.tabs[0].share = 3.0;
    let first = &mut app.terminal.tabs[0].split.as_mut().unwrap().others[0];
    first.history = (0, 100);
    first.scroll = 3;
    first.scroll_frac = 0.25;
    first.cwd = b"/retained/cwd".to_vec();
    let shares = app.terminal.tab().unwrap().pane_shares();

    app.move_terminal_to_editor();
    paint(&mut app);
    let document = app.editor.active().unwrap();
    assert!(document.terminal && !document.shows_text() && !document.edits_text());
    let document = document.id;
    assert!(!app.terminal.open);
    assert_eq!(app.terminal.editor_document(), Some(document));
    assert_eq!(app.terminal.groups.len(), 1);
    assert_eq!(app.terminal.tab().unwrap().pane_shares(), shares);
    let retained = app
        .terminal
        .tab()
        .unwrap()
        .panes()
        .find(|tab| tab.id == 1)
        .unwrap();
    assert_eq!(retained.rows[0].text, "retained output");
    assert_eq!(
        (retained.history, retained.scroll, retained.scroll_frac),
        ((0, 100), 3, 0.25)
    );
    assert_eq!(retained.cwd, b"/retained/cwd");
    assert_eq!(app.terminal_view().y, app.layout.editor.y);

    app.move_editor_terminal_to_panel(document);
    paint(&mut app);
    assert!(app.editor.document(document).is_none());
    assert_eq!(app.editor.active().unwrap().id, file);
    assert!(app.terminal.open);
    assert_eq!(app.terminal.editor_document(), None);
    assert_eq!(app.terminal.tab().unwrap().pane_shares(), shares);
    let retained = app
        .terminal
        .tab()
        .unwrap()
        .panes()
        .find(|tab| tab.id == 1)
        .unwrap();
    assert_eq!(retained.rows[0].text, "retained output");
    assert_eq!(
        (retained.history, retained.scroll, retained.scroll_frac),
        ((0, 100), 3, 0.25)
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_drag_reorders_splits_and_returns_to_the_dock() {
    let (mut app, dir, file) = terminal_app("terminal-editor-drag");
    let panel_tab = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Tab(0))
        .unwrap()
        .0;
    let body = app.layout.editor;
    drag(
        &mut app,
        panel_tab,
        (body.x + body.w / 2.0, body.y + body.h / 2.0),
    );
    let terminal = app.editor.active().unwrap().id;
    assert!(app.editor.active().unwrap().terminal);
    assert_eq!(app.terminal.tab().unwrap().id, 1);

    let source = editor_tab(&app, terminal);
    let target = editor_tab(&app, file);
    drag(
        &mut app,
        source,
        (target.x + 4.0, target.y + target.h / 2.0),
    );
    assert_eq!(
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.id)
            .collect::<Vec<_>>(),
        [terminal, file]
    );

    let source = editor_tab(&app, terminal);
    let body = app.layout.editor;
    drag(
        &mut app,
        source,
        (body.right() - 12.0, body.y + body.h / 2.0),
    );
    assert!(app.editor.panes.is_split());
    assert_eq!(
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.id)
            .collect::<Vec<_>>(),
        [terminal]
    );
    assert!(
        app.editor
            .panes
            .others
            .iter()
            .any(|pane| pane.tabs == [file])
    );
    assert_eq!(app.terminal.tab().unwrap().id, 1);

    let source = editor_tab(&app, terminal);
    let start = (source.x + 12.0, source.y + source.h / 2.0);
    app.pointer.last_click = None;
    app.on_mouse_move(start.0, start.1);
    app.on_mouse_down(MouseButton::Left);
    let body = app.layout.editor;
    app.on_mouse_move(body.x + body.w / 2.0, body.bottom() - 2.0);
    paint(&mut app);
    assert!(app.terminal.open);
    assert!(app.terminal.want.is_empty());
    let panel = app.layout.terminal;
    app.on_mouse_move(panel.x + panel.w / 2.0, panel.y + panel.h / 2.0);
    app.on_mouse_up(MouseButton::Left);
    paint(&mut app);
    assert!(!app.editor.panes.is_split());
    assert!(app.editor.document(terminal).is_none());
    assert_eq!(app.editor.active().unwrap().id, file);
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    assert_eq!(app.terminal.tab().unwrap().rows[0].text, "retained output");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_hidden_tabs_keep_messages_without_claiming_visible_frames() {
    let (mut app, dir, file) = terminal_app("terminal-editor-hidden");
    app.move_terminal_to_editor();
    let terminal = app.editor.active().unwrap().id;
    app.activate_tab(app.editor.index_of(file).unwrap());
    let blocks = FromHelper::Blocks {
        tab: 1,
        blocks: Vec::new(),
        early: false,
    };
    assert!(!app.terminal.message_is_shown(&blocks));
    app.terminal_message(FromHelper::Event {
        tab: 1,
        event: Event::Title("background title".into()),
    });
    app.terminal.tabs[0].name.clear();
    paint(&mut app);
    assert_eq!(
        app.editor.document(terminal).unwrap().name(),
        "background title"
    );
    app.activate_tab(app.editor.index_of(terminal).unwrap());
    assert!(app.terminal.message_is_shown(&blocks));
    assert_eq!(app.focus, Focus::Terminal);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_close_removes_only_its_session_and_native_tab() {
    let (mut app, dir, file) = terminal_app("terminal-editor-close");
    app.terminal.tabs.push(TermTab::new(2, app.terminal_size()));
    app.move_terminal_to_editor();
    let terminal = app.editor.active().unwrap().id;
    app.close_tab(app.editor.index_of(terminal).unwrap());
    paint(&mut app);
    assert!(app.editor.document(terminal).is_none());
    assert_eq!(app.editor.active().unwrap().id, file);
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [2]
    );
    assert!(
        app.terminal
            .groups
            .iter()
            .all(|group| group.editor.is_none())
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_invalid_drop_and_cancellation_leave_the_session_in_place() {
    let (mut app, dir, _) = terminal_app("terminal-editor-cancel");
    app.move_terminal_to_editor();
    paint(&mut app);
    let terminal = app.editor.active().unwrap().id;
    let source = editor_tab(&app, terminal);
    let outside = (app.layout.window.right() + 100.0, -40.0);
    drag(&mut app, source, outside);
    assert_eq!(app.terminal.editor_document(), Some(terminal));
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    assert!(!app.terminal.open);

    let source = editor_tab(&app, terminal);
    app.pointer.last_click = None;
    app.on_mouse_move(source.x + 12.0, source.y + source.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    let body = app.layout.editor;
    app.on_mouse_move(body.x + body.w / 2.0, body.bottom() - 2.0);
    assert!(app.terminal.open);
    app.cancel_tab_drag();
    paint(&mut app);
    assert!(!app.terminal.open);
    assert_eq!(app.terminal.editor_document(), Some(terminal));
    assert_eq!(app.terminal.tab().unwrap().id, 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_alt_drag_moves_a_single_live_session_instead_of_duplicating_it() {
    let (mut app, dir, file) = terminal_app("terminal-editor-alt");
    app.move_terminal_to_editor();
    paint(&mut app);
    let terminal = app.editor.active().unwrap().id;
    let source = app.editor.panes.focused;
    app.pointer.modifiers = winit::keyboard::ModifiersState::ALT;
    app.drop_tabs(
        &[terminal],
        terminal,
        TabDrop::Split {
            pane: source,
            axis: Axis::Row,
            before: false,
        },
        true,
    );
    paint(&mut app);
    assert_eq!(
        app.editor
            .tabs()
            .iter()
            .map(|doc| doc.id)
            .collect::<Vec<_>>(),
        [terminal]
    );
    let other = app
        .editor
        .panes
        .others
        .iter()
        .find(|pane| pane.id == source)
        .unwrap();
    assert_eq!(other.tabs, [file]);
    assert_eq!(
        app.terminal
            .all_tabs()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [1]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

fn input_region_pixels(app: &App, rect: Rect) -> Vec<u32> {
    let image = app.frame.renderer.as_ref().unwrap().image().unwrap();
    let left = (rect.x * SCALE).round() as usize;
    let top = (rect.y * SCALE).round() as usize;
    let width = (rect.w * SCALE).round() as usize;
    let height = (rect.h * SCALE).round() as usize;
    let stride = image.width as usize;
    let mut pixels = Vec::with_capacity(width * height);
    for row in top..top + height {
        pixels.extend_from_slice(&image.pixels[row * stride + left..row * stride + left + width]);
    }
    pixels
}

#[test]
fn terminal_editor_composition_is_visible_only_in_the_focused_session() {
    let (mut app, dir, _) = terminal_app("terminal-editor-ime-owner");
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(2, size));
    app.move_terminal_to_editor();
    paint(&mut app);
    let panel = app.terminal.panel_groups().next().unwrap();
    let region = |app: &App| {
        let grid = app.terminal_grid();
        Rect::new(grid.x, grid.y, 240.0, app.fonts.terminal_line_height + 2.0)
    };
    let editor_region = region(&app);
    let panel_region = app.with_terminal_group(panel, |app| region(app));
    let editor_before = input_region_pixels(&app, editor_region);
    let panel_before = input_region_pixels(&app, panel_region);
    app.on_ime(winit::event::Ime::Preedit("EDITOR_ONLY".into(), None));
    paint(&mut app);
    assert_eq!(input_region_pixels(&app, panel_region), panel_before);
    assert_ne!(input_region_pixels(&app, editor_region), editor_before);

    app.on_ime(winit::event::Ime::Preedit(String::new(), None));
    app.focus_terminal_group(panel);
    paint(&mut app);
    let editor_before = input_region_pixels(&app, editor_region);
    let panel_before = input_region_pixels(&app, panel_region);
    app.on_ime(winit::event::Ime::Preedit("PANEL_ONLY".into(), None));
    paint(&mut app);
    assert_eq!(input_region_pixels(&app, editor_region), editor_before);
    assert_ne!(input_region_pixels(&app, panel_region), panel_before);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn terminal_editor_relocation_hover_shows_tooltips_for_both_destinations() {
    let (mut app, dir, _) = terminal_app("terminal-editor-hover");
    let editor = app
        .hits
        .terminal
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Editor)
        .unwrap()
        .0;
    app.on_mouse_move(editor.x + editor.w / 2.0, editor.y + editor.h / 2.0);
    if let Some(since) = app.overlays.tooltip.since {
        app.overlays.tooltip.since = since.checked_sub(std::time::Duration::from_secs(5));
    }
    app.tick();
    paint(&mut app);
    assert!(app.overlays.tooltip.shown);
    assert_eq!(crate::view::tests::tooltip(&app).unwrap().0, editor);

    app.move_terminal_to_editor();
    paint(&mut app);
    let panel = app.layout.terminal_return;
    app.on_mouse_move(panel.x + panel.w / 2.0, panel.y + panel.h / 2.0);
    if let Some(since) = app.overlays.tooltip.since {
        app.overlays.tooltip.since = since.checked_sub(std::time::Duration::from_secs(5));
    }
    app.tick();
    paint(&mut app);
    assert!(app.overlays.tooltip.shown);
    assert_eq!(crate::view::tests::tooltip(&app).unwrap().0, panel);
    std::fs::remove_dir_all(dir).unwrap();
}

/// 标签栏的「+」：编辑区没有终端时直接新建文件；有终端时弹出菜单，「新建终端」在当前窗格建一个
/// 编辑器终端，用默认 shell 启动，不打开终端面板。
// 记录发给辅助进程的消息用 sh 脚本冒充辅助进程。
#[cfg(unix)]
#[test]
fn the_plus_button_offers_a_terminal_once_one_is_in_the_editor() {
    use crate::app::input::context_menu::{MenuCommand, MenuTarget};
    let (mut app, dir, _) = terminal_app("terminal-editor-new");
    let log = app.attach_recording_helper(&dir);
    // 「+」随标签增多右移，每次点击前重新取位置。
    let plus = |app: &App| {
        let button = app.tabs.new_tab;
        (button.x + button.w / 2.0, button.y + button.h / 2.0)
    };
    let count = app.editor.documents.len();
    let at = plus(&app);
    click(&mut app, at);
    assert!(app.overlays.context_menu.is_none());
    assert_eq!(app.editor.documents.len(), count + 1);

    app.move_terminal_to_editor();
    paint(&mut app);
    assert!(!app.terminal.open);
    let at = plus(&app);
    click(&mut app, at);
    let menu = app.overlays.context_menu.as_ref().map(|m| &m.target);
    assert_eq!(menu, Some(&MenuTarget::NewTab));
    let listed: Vec<_> = menu_commands(&app).into_iter().map(|(c, _)| c).collect();
    assert!(
        listed.starts_with(&[MenuCommand::NewUntitled, MenuCommand::NewEditorTerminal]),
        "{listed:?}"
    );

    let pane = app.editor.panes.focused;
    app.run_menu_command(MenuCommand::NewEditorTerminal);
    paint(&mut app);
    let terminals = app
        .editor
        .documents
        .iter()
        .filter(|doc| doc.terminal)
        .count();
    assert_eq!(terminals, 2);
    assert!(app.editor.active().is_some_and(|doc| doc.terminal));
    assert_eq!(app.editor.panes.focused, pane);
    assert!(!app.terminal.open, "面板没有打开");
    let spawned = app.sent_to_helper(&log).into_iter();
    let spawned = spawned.filter(|m| matches!(m, winc_pty::protocol::ToHelper::Spawn { .. }));
    assert_eq!(spawned.count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 「终端：在编辑区新建」：面板收起、还没有任何终端时同样在当前窗格建一个编辑器终端，面板保持
/// 收起；终端按窗格的大小启动，建好后不必再改大小。
#[cfg(unix)]
#[test]
fn the_new_editor_terminal_command_works_without_a_panel() {
    let dir = sample_folder("terminal-editor-command");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_enabled = Some(true);
    let log = app.attach_recording_helper(&dir);
    assert!(!app.terminal.open && app.terminal.tab_count() == 0);
    app.run_action(crate::keymap::Action::NewEditorTerminal);
    paint(&mut app);
    assert!(app.editor.active().is_some_and(|doc| doc.terminal));
    assert!(!app.terminal.open);
    paint(&mut app);
    let sent = app.sent_to_helper(&log);
    let spawned = sent
        .iter()
        .filter(|m| matches!(m, winc_pty::protocol::ToHelper::Spawn { .. }));
    assert_eq!(spawned.count(), 1);
    let resized = sent
        .iter()
        .any(|m| matches!(m, winc_pty::protocol::ToHelper::Resize { .. }));
    assert!(!resized, "{sent:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dual_terminal_panels_are_visible_focusable_resizable_and_saved() {
    let (mut app, dir, _) = terminal_app("dual-terminal-panels");
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(2, size));
    app.terminal.active = 1;
    app.move_terminal_to_new_group();
    app.set_terminal_dual();
    paint(&mut app);
    let cards = app.terminal_group_cards_in(app.layout.terminal);
    assert_eq!(cards.len(), 2);
    assert!(cards[0].w > 0.0 && cards[0].h > 0.0, "{cards:?}");
    assert!(cards[1].w > 0.0 && cards[1].h > 0.0, "{cards:?}");
    assert!(
        cards[0].right() < cards[1].x && cards[0].y > cards[1].y,
        "{cards:?}"
    );
    for (at, id) in [(0, 1), (1, 2)] {
        let card = cards[at];
        assert!(
            app.hits.terminal_groups[at]
                .iter()
                .any(|(_, hit)| *hit == HeaderHit::Tab(0))
        );
        click(&mut app, (card.x + 30.0, card.y + card.h * 0.7));
        assert_eq!(app.terminal.group_at, at);
        assert_eq!(app.terminal.tab().map(|tab| tab.id), Some(id));
    }
    let divider = app.layout.terminal_secondary_divider;
    let old_width = app.layout.terminal_secondary.w;
    app.on_mouse_move(divider.x + divider.w / 2.0, divider.y + divider.h / 2.0);
    app.on_mouse_down(MouseButton::Left);
    app.on_mouse_move(divider.x - 40.0, divider.y + divider.h / 2.0);
    app.on_mouse_up(MouseButton::Left);
    assert!(app.layout.terminal_secondary.w > old_width);
    let saved = app.terminal_session_with_tabs(&[]).unwrap();
    assert!(saved.dual && saved.open);
    assert_eq!(saved.groups.len(), 2);
    let mut restored = app_with(&dir.join("short.rs"), false);
    restored.config.terminal_enabled = Some(true);
    restored.restore_terminal(&saved);
    assert!(restored.terminal.dual);
    assert_eq!(restored.terminal.group_count(), 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn enabling_dual_from_one_terminal_queues_a_second_in_the_right_group() {
    use crate::app::input::context_menu::MenuCommand;
    let (mut app, dir, _) = terminal_app("dual-terminal-create");
    app.set_terminal_dual();
    assert!(app.terminal.dual);
    assert_eq!(app.terminal.group_count(), 2);
    assert_eq!(app.terminal.group_tabs(0)[0].id, 1);
    assert_eq!(app.terminal.group_at, 1);
    assert_eq!(app.terminal.want.len(), 1);
    assert!(app.menu_checked(MenuCommand::TerminalPositionBoth));
    assert!(!app.menu_checked(MenuCommand::TerminalPosition(false)));
    let _ = std::fs::remove_dir_all(dir);
}

/// Run with `WINC_PTY` pointing at a built Windows helper and its ConPTY DLLs.
#[cfg(windows)]
#[test]
#[ignore = "requires a built winc-pty and ConPTY"]
fn dual_terminals_run_independent_windows_shells() {
    let dir = sample_folder("terminal-dual-live");
    let mut app = app_with(&dir.join("short.rs"), false);
    app.config.terminal_shell = Some("powershell.exe".to_owned());
    app.config.terminal_enabled = Some(true);
    app.toggle_terminal();
    assert!(app.terminal.error.is_none(), "{:?}", app.terminal.error);
    let wait = |app: &mut App, done: &dyn Fn(&App) -> bool| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !done(app) {
            assert!(
                std::time::Instant::now() < deadline,
                "terminal timeout: {:?}",
                app.terminal.error
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
            app.poll_terminal();
            paint(app);
            app.after_terminal_frame();
        }
    };
    wait(&mut app, &|app| app.terminal.tab().is_some());
    app.set_terminal_dual();
    wait(&mut app, &|app| {
        app.terminal.group_count() == 2
            && !app.terminal.group_tabs(0).is_empty()
            && !app.terminal.group_tabs(1).is_empty()
    });
    let contains = |app: &App, at: usize, marker: &str| {
        app.terminal
            .group_tabs(at)
            .iter()
            .any(|tab| tab.rows.iter().any(|line| line.trimmed().contains(marker)))
    };
    app.focus_terminal_group(0);
    app.terminal_input(b"echo WINC_BOTTOM_4072\r".to_vec());
    app.focus_terminal_group(1);
    app.terminal_input(b"echo WINC_RIGHT_9305\r".to_vec());
    wait(&mut app, &|app| {
        contains(app, 0, "WINC_BOTTOM_4072") && contains(app, 1, "WINC_RIGHT_9305")
    });
    assert!(!contains(&app, 0, "WINC_RIGHT_9305"));
    assert!(!contains(&app, 1, "WINC_BOTTOM_4072"));
    let old_right = app.terminal.group_tabs(1)[0].id;
    app.confirmed_terminal_close(old_right, true);
    paint(&mut app);
    assert!(!app.terminal.dual_right_open);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    assert!(contains(&app, 0, "WINC_BOTTOM_4072"));
    let button = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::TerminalRight)
        .unwrap()
        .0;
    click(
        &mut app,
        (button.x + button.w / 2.0, button.y + button.h / 2.0),
    );
    wait(&mut app, &|app| {
        app.terminal.group_count() == 2 && !app.terminal.group_tabs(1).is_empty()
    });
    assert_ne!(app.terminal.group_tabs(1)[0].id, old_right);
    app.focus_terminal_group(1);
    app.terminal_input(b"echo WINC_RIGHT_REOPENED_5286\r".to_vec());
    wait(&mut app, &|app| {
        contains(app, 1, "WINC_RIGHT_REOPENED_5286")
    });
    assert!(contains(&app, 0, "WINC_BOTTOM_4072"));
    let reopened = app.terminal.group_tabs(1)[0].id;
    app.terminal_input(
        b"Start-Sleep -Milliseconds 700; Write-Output ('WINC_HIDDEN_' + 'REFRESH_6294')\r".to_vec(),
    );
    app.toggle_dual_terminal(true);
    assert!(!app.terminal.dual_right_open);
    let until = std::time::Instant::now() + std::time::Duration::from_millis(1200);
    while std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(20));
        app.poll_terminal();
        paint(&mut app);
        app.after_terminal_frame();
    }
    app.toggle_dual_terminal(true);
    assert_eq!(app.terminal.group_tabs(1)[0].id, reopened);
    wait(&mut app, &|app| {
        contains(app, 1, "WINC_HIDDEN_REFRESH_6294")
    });
    let _ = std::fs::remove_dir_all(dir);
}

fn two_docked_terminals(name: &str) -> (App, PathBuf) {
    let (mut app, dir, _) = terminal_app(name);
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(2, size));
    app.terminal.active = 1;
    app.move_terminal_to_new_group();
    app.set_terminal_dual();
    paint(&mut app);
    (app, dir)
}

#[test]
fn closing_the_last_right_terminal_hides_the_area_and_status_button_reopens_it() {
    let (mut app, dir) = two_docked_terminals("dual-close-right");
    let close = app.hits.terminal_groups[1]
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Close(0))
        .unwrap()
        .0;
    click(&mut app, (close.x + close.w / 2.0, close.y + close.h / 2.0));
    paint(&mut app);
    assert!(!app.terminal.dual_right_open);
    assert!(app.terminal.dual_bottom_open);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    assert_eq!(app.terminal.tab().map(|tab| tab.id), Some(1));
    let button = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::TerminalRight)
        .unwrap()
        .0;
    click(
        &mut app,
        (button.x + button.w / 2.0, button.y + button.h / 2.0),
    );
    paint(&mut app);
    assert!(app.terminal.dual_right_open);
    assert!(app.layout.terminal_secondary.w > 0.0);
    assert_eq!(app.terminal.group_count(), 2);
    assert_eq!(app.terminal.group_tabs(0)[0].id, 1);
    assert_eq!(app.terminal.want.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn closing_the_bottom_terminal_keeps_the_right_and_bottom_can_be_reopened() {
    let (mut app, dir) = two_docked_terminals("dual-close-bottom");
    let close = app.hits.terminal_groups[0]
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Close(0))
        .unwrap()
        .0;
    click(&mut app, (close.x + close.w / 2.0, close.y + close.h / 2.0));
    paint(&mut app);
    assert!(!app.terminal.dual_bottom_open && app.terminal.dual_right_open);
    assert!(app.terminal.dual_first_right);
    assert_eq!(app.layout.terminal.h, 0.0);
    assert_eq!(app.terminal.tab().map(|tab| tab.id), Some(2));
    let button = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Terminal)
        .unwrap()
        .0;
    click(
        &mut app,
        (button.x + button.w / 2.0, button.y + button.h / 2.0),
    );
    paint(&mut app);
    assert!(app.terminal.dual_bottom_open && !app.terminal.dual_first_right);
    assert!(app.layout.terminal.h > 0.0);
    assert_eq!(app.terminal.group_tabs(1)[0].id, 2);
    assert_eq!(app.terminal.want.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn hiding_and_reopening_the_right_panel_keeps_its_terminal() {
    let (mut app, dir) = two_docked_terminals("dual-hide-right");
    let hide = app.hits.terminal_groups[1]
        .iter()
        .find(|(_, hit)| *hit == HeaderHit::Hide)
        .unwrap()
        .0;
    click(&mut app, (hide.x + hide.w / 2.0, hide.y + hide.h / 2.0));
    paint(&mut app);
    assert!(!app.terminal.dual_right_open);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    assert_eq!(app.terminal.group_tabs(1)[0].id, 2);
    let button = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::TerminalRight)
        .unwrap()
        .0;
    click(
        &mut app,
        (button.x + button.w / 2.0, button.y + button.h / 2.0),
    );
    paint(&mut app);
    assert!(app.terminal.dual_right_open);
    assert!(app.layout.terminal_secondary.w > 0.0);
    assert_eq!(app.terminal.group_tabs(1)[0].id, 2);
    assert!(app.terminal.want.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn each_status_switch_reopens_its_own_hidden_session_even_when_both_are_hidden() {
    let (mut app, dir) = two_docked_terminals("dual-hide-both");
    app.toggle_dual_terminal(true);
    app.toggle_dual_terminal(false);
    paint(&mut app);
    assert!(!app.terminal.open);
    assert_eq!(app.layout.terminal.h, 0.0);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    let right = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::TerminalRight)
        .unwrap()
        .0;
    click(&mut app, (right.x + right.w / 2.0, right.y + right.h / 2.0));
    paint(&mut app);
    assert!(app.terminal.open && app.terminal.dual_right_open && !app.terminal.dual_bottom_open);
    assert_eq!(app.terminal.tab().map(|tab| tab.id), Some(2));
    assert_eq!(app.layout.terminal.h, 0.0);
    let bottom = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::Terminal)
        .unwrap()
        .0;
    click(
        &mut app,
        (bottom.x + bottom.w / 2.0, bottom.y + bottom.h / 2.0),
    );
    paint(&mut app);
    assert!(app.terminal.dual_bottom_open && app.terminal.dual_right_open);
    assert_eq!(app.terminal.group_tabs(0)[0].id, 1);
    assert_eq!(app.terminal.group_tabs(1)[0].id, 2);
    assert!(app.terminal.want.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn right_only_session_restores_on_the_right_and_bottom_can_be_reopened() {
    let (mut app, dir) = two_docked_terminals("dual-restore-right-only");
    app.focus_terminal_group(0);
    app.confirmed_terminal_close(1, true);
    paint(&mut app);
    let saved = app.terminal_session_with_tabs(&[]).unwrap();
    assert!(
        saved.dual && saved.dual_first_right && saved.dual_right_open && !saved.dual_bottom_open
    );
    let mut state = winc_config::State::default();
    state.set_session(winc_config::Session {
        folder: dir.clone(),
        terminal: Some(saved),
        ..Default::default()
    });
    let json = state.to_json();
    let parsed = winc_config::State::parse(&json);
    let saved = parsed.session_for(&dir).unwrap().terminal.as_ref().unwrap();
    let mut restored = app_with(&dir.join("short.rs"), false);
    restored.config.terminal_enabled = Some(true);
    restored.restore_terminal(saved);
    paint(&mut restored);
    assert!(restored.terminal.dual_first_right && restored.terminal.dual_right_open);
    assert!(!restored.terminal.dual_bottom_open);
    assert!(restored.layout.terminal_secondary.w > 0.0);
    assert_eq!(restored.layout.terminal.h, 0.0);
    restored.toggle_dual_terminal(false);
    paint(&mut restored);
    assert!(restored.terminal.dual_bottom_open && restored.terminal.dual_right_open);
    assert!(!restored.terminal.dual_first_right);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn enabling_dual_from_a_right_panel_keeps_existing_shell_on_the_right() {
    let (mut app, dir, _) = terminal_app("dual-from-right");
    app.config.terminal_right = Some(true);
    app.relayout();
    app.set_terminal_dual();
    paint(&mut app);
    assert!(app.terminal.dual_bottom_open && app.terminal.dual_right_open);
    assert_eq!(app.terminal.group_tabs(1)[0].id, 1);
    assert!(app.terminal.group_tabs(0).is_empty());
    assert_eq!(app.terminal.want.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn moving_the_last_right_tab_to_bottom_hides_right_and_allows_reopening() {
    use crate::app::terminal::groups::GroupDrop;
    let (mut app, dir) = two_docked_terminals("dual-move-last-right");
    app.move_terminal_tab(2, GroupDrop::Into { group: 0, at: None });
    paint(&mut app);
    assert!(!app.terminal.dual_right_open && app.terminal.dual_bottom_open);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    assert_eq!(
        app.terminal
            .group_tabs(0)
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    app.toggle_dual_terminal(true);
    paint(&mut app);
    assert!(app.terminal.dual_right_open && app.layout.terminal_secondary.w > 0.0);
    assert_eq!(app.terminal.want.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn moving_the_last_bottom_tab_to_right_hides_bottom_and_keeps_right() {
    use crate::app::terminal::groups::GroupDrop;
    let (mut app, dir) = two_docked_terminals("dual-move-last-bottom");
    app.move_terminal_tab(1, GroupDrop::Into { group: 1, at: None });
    paint(&mut app);
    assert!(!app.terminal.dual_bottom_open && app.terminal.dual_right_open);
    assert!(app.terminal.dual_first_right);
    assert_eq!(app.layout.terminal.h, 0.0);
    assert_eq!(
        app.terminal
            .group_tabs(0)
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [2, 1]
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn old_dual_session_with_only_one_panel_does_not_restore_an_empty_right_side() {
    let (mut app, dir, _) = terminal_app("dual-legacy-empty-side");
    app.terminal = Default::default();
    let saved = winc_config::TerminalSession {
        tabs: vec![dir.clone()],
        open: true,
        dual: true,
        dual_bottom_open: true,
        dual_right_open: true,
        ..Default::default()
    };
    app.restore_terminal(&saved);
    paint(&mut app);
    assert!(app.terminal.dual_bottom_open && !app.terminal.dual_right_open);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn moving_right_terminal_to_editor_closes_right_without_closing_bottom() {
    let (mut app, dir) = two_docked_terminals("dual-right-to-editor");
    app.focus_terminal_group(1);
    app.move_terminal_to_editor();
    paint(&mut app);
    assert!(!app.terminal.dual_right_open && app.terminal.dual_bottom_open);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    assert!(
        app.editor
            .active()
            .is_some_and(|document| document.terminal)
    );
    assert!(app.terminal.all_tabs().any(|tab| tab.id == 1));
    assert!(app.terminal.all_tabs().any(|tab| tab.id == 2));
    app.toggle_dual_terminal(true);
    paint(&mut app);
    assert!(app.terminal.dual_right_open && app.layout.terminal_secondary.w > 0.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn after_closing_both_last_tabs_either_side_can_start_alone() {
    let (mut app, dir) = two_docked_terminals("dual-close-both");
    app.confirmed_terminal_close(2, true);
    app.confirmed_terminal_close(1, true);
    paint(&mut app);
    assert!(!app.terminal.open && !app.terminal.dual_bottom_open && !app.terminal.dual_right_open);
    let right = app
        .hits
        .status
        .iter()
        .find(|(_, item)| *item == StatusItem::TerminalRight)
        .unwrap()
        .0;
    click(&mut app, (right.x + right.w / 2.0, right.y + right.h / 2.0));
    paint(&mut app);
    assert!(app.terminal.open && app.terminal.dual_right_open && !app.terminal.dual_bottom_open);
    assert!(app.terminal.dual_first_right);
    assert!(app.layout.terminal_secondary.w > 0.0);
    assert_eq!(app.layout.terminal.h, 0.0);
    assert_eq!(app.terminal.want.len(), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dual_terminal_panels_remain_visible_in_a_narrow_window() {
    let (mut app, dir) = two_docked_terminals("dual-narrow-window");
    for (width, height) in [(640.0, 480.0), (480.0, 320.0)] {
        app.frame.renderer = Some(
            Renderer::offscreen(width, height, SCALE, app.palette.frame_bg, None, None).unwrap(),
        );
        paint(&mut app);
        let bottom = app.layout.terminal;
        let right = app.layout.terminal_secondary;
        assert!(
            bottom.w > 0.0 && bottom.h > 0.0,
            "{width}x{height}: {bottom:?}"
        );
        assert!(
            right.w > 0.0 && right.h > 0.0,
            "{width}x{height}: {right:?}"
        );
        assert!(
            bottom.right() <= right.x,
            "{width}x{height}: {bottom:?} {right:?}"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn terminal_shortcut_and_status_switches_reopen_after_both_panels_are_hidden() {
    let (mut app, dir) = two_docked_terminals("dual-shortcut-switches");
    app.focus_terminal_group(1);
    app.toggle_terminal();
    assert!(!app.terminal.dual_right_open && app.terminal.dual_bottom_open);
    app.toggle_terminal();
    assert!(!app.terminal.open && !app.terminal.dual_bottom_open && !app.terminal.dual_right_open);
    app.toggle_terminal();
    assert!(app.terminal.open && app.terminal.dual_bottom_open && !app.terminal.dual_right_open);
    assert_eq!(app.terminal.tab().map(|tab| tab.id), Some(1));
    app.toggle_dual_terminal(true);
    assert!(app.terminal.dual_right_open);
    assert_eq!(app.terminal.tab().map(|tab| tab.id), Some(2));
    app.set_terminal_open(false);
    app.toggle_dual_terminal(true);
    assert!(app.terminal.open && app.terminal.dual_right_open);
    assert_eq!(app.terminal.tab().map(|tab| tab.id), Some(2));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn right_area_closes_only_after_its_last_tab_is_closed() {
    let (mut app, dir) = two_docked_terminals("dual-right-multiple-tabs");
    app.focus_terminal_group(1);
    let size = app.terminal_size();
    app.terminal.tabs.push(TermTab::new(3, size));
    app.terminal.active = 1;
    app.confirmed_terminal_close(2, true);
    paint(&mut app);
    assert!(app.terminal.dual_right_open && app.layout.terminal_secondary.w > 0.0);
    assert_eq!(app.terminal.group_tabs(1)[0].id, 3);
    app.confirmed_terminal_close(3, true);
    paint(&mut app);
    assert!(!app.terminal.dual_right_open);
    assert_eq!(app.layout.terminal_secondary.w, 0.0);
    assert_eq!(app.terminal.group_tabs(0)[0].id, 1);
    let _ = std::fs::remove_dir_all(dir);
}
