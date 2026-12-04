use super::*;
use block::MarkdownBlock;
use zui::api::{event::*, widget::Invalidation};
use zui::core::Tree;
use zui::types::{Point, Size};

// Filesystem fixtures are test-only; the application starts with no documents.
fn workspace_app(families: Vec<String>) -> (tempfile::TempDir, crate::NoteApp) {
    let directory = tempfile::tempdir().unwrap();
    let source = "# 布局测试\n\n这是 **用于测试排版** 的段落。\n\n## 第二节\n\n支持 *强调* 和 `代码`。\n\n- 第一项\n- 第二项\n- 第三项\n\n> 引用内容\n\n```rust\nfn main() {\n    println!(\"test\");\n}\n```\n\n末尾段落\n";
    for index in 1..=7 {
        std::fs::write(directory.path().join(format!("{index}.md")), source).unwrap();
    }
    let mut app = crate::NoteApp::new(families);
    app.open_path(&directory.path().join("1.md")).unwrap();
    (directory, app)
}

fn key(key: Key, text: Option<&str>, control: bool) -> InputEvent {
    InputEvent::Key(KeyInput {
        key,
        text: text.map(str::to_owned),
        pressed: true,
        repeat: false,
        modifiers: Modifiers {
            control,
            ..Default::default()
        },
    })
}
fn prepare(tree: &mut Tree, text: &mut zui::text::ParleyText) {
    tree.layout_with_text(
        &mut zui::layout::TaffyLayout::default(),
        text,
        Size::new(700.0, 600.0),
    )
    .unwrap();
}
fn block_ids(tree: &Tree) -> Vec<zui::types::NodeId> {
    let mut result = Vec::new();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        if matches!(tree.key(id).unwrap(), Some(zui::api::view::Key::Number(_))) {
            result.push(id);
        }
        pending.extend(tree.children(id).unwrap().iter().rev());
    }
    result
}
fn state(tree: &mut Tree, id: zui::types::NodeId) -> (bool, String, usize, bool) {
    let mut result = None;
    tree.update_widget::<MarkdownBlock>(id, Invalidation::None, |b| result = Some(b.test_state()))
        .unwrap();
    result.unwrap()
}
fn click(tree: &mut Tree, text: &mut zui::text::ParleyText, point: Point) {
    tree.dispatch_input(InputEvent::PointerButton {
        button: PointerButton::Primary,
        pressed: true,
        position: Some(point),
    })
    .unwrap();
    prepare(tree, text);
    tree.dispatch_input(InputEvent::PointerButton {
        button: PointerButton::Primary,
        pressed: false,
        position: Some(point),
    })
    .unwrap();
    prepare(tree, text);
}

#[test]
fn click_reveals_only_target_maps_caret_and_preserves_history_and_ime() {
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let mut model = MarkdownEditor::new("# 中文标题\n\n这是 **粗体内容**。\n\n第三段\n");
    let mut tree = Tree::from_view(model.view(&families, 1), Default::default()).unwrap();
    prepare(&mut tree, &mut text);
    let ids = block_ids(&tree);
    assert_eq!(ids.len(), 3);
    assert!(!state(&mut tree, ids[0]).0);
    let mut local = None;
    tree.update_widget::<MarkdownBlock>(ids[1], Invalidation::None, |b| {
        local = Some(b.test_preview_point("粗"))
    })
    .unwrap();
    let bounds = tree.presented_bounds(ids[1]).unwrap();
    let local = local.unwrap();
    click(
        &mut tree,
        &mut text,
        Point::new(bounds.origin.x + local.x, bounds.origin.y + local.y),
    );
    assert!(state(&mut tree, ids[1]).0);
    assert!(!state(&mut tree, ids[0]).0);
    let before = state(&mut tree, ids[1]);
    assert_eq!(before.2, before.1.find("粗").unwrap());
    let r = tree
        .dispatch_input(key(Key::Character("新".into()), Some("新"), false))
        .unwrap();
    for event in r.actions {
        if let Some((i, source)) = MarkdownEditor::map_action(&event) {
            model.apply(i, source);
        }
    }
    tree.reconcile(model.view(&families, 1)).unwrap();
    prepare(&mut tree, &mut text);
    assert!(model.source().contains("**新粗体内容**"));
    tree.dispatch_input(InputEvent::ImePreedit {
        text: "你好".into(),
        cursor: Some((6, 6)),
    })
    .unwrap();
    prepare(&mut tree, &mut text);
    assert!(state(&mut tree, ids[1]).3);
    tree.reconcile(model.view(&families, 1)).unwrap();
    prepare(&mut tree, &mut text);
    assert!(state(&mut tree, ids[1]).3);
    tree.dispatch_input(InputEvent::ImeCommit("你好".into()))
        .unwrap();
    prepare(&mut tree, &mut text);
    assert!(state(&mut tree, ids[1]).1.contains("新你好粗"));
    tree.dispatch_input(key(Key::Character("z".into()), None, true))
        .unwrap();
    prepare(&mut tree, &mut text);
    assert!(!state(&mut tree, ids[1]).1.contains("你好"));
    let other = tree.presented_bounds(ids[2]).unwrap();
    click(
        &mut tree,
        &mut text,
        Point::new(other.origin.x + 20.0, other.origin.y + 20.0),
    );
    assert!(!state(&mut tree, ids[1]).0);
    assert!(state(&mut tree, ids[2]).0);
    tree.dispatch_input(key(Key::Escape, None, false)).unwrap();
    prepare(&mut tree, &mut text);
    assert!(!state(&mut tree, ids[2]).0);
    tree.scene().unwrap().validate(Default::default()).unwrap();
}

#[test]
fn document_switch_keeps_source() {
    let mut editor = MarkdownEditor::new("# 标题\n\n原文\n");
    editor.apply(1, "修改 **加粗**".into());
    assert_eq!(editor.source(), "# 标题\n\n修改 **加粗**\n");
}

#[test]
fn full_window_layout_and_cpu_render() {
    use zui::app::ViewApplication;
    use zui::paint::{Frame, OffscreenRenderer};
    use zui::types::Extent;
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let (_workspace, app) = workspace_app(families);
    let mut tree = Tree::from_view(app.view(), Default::default()).unwrap();
    let size = Size::new(1120.0, 760.0);
    tree.layout_with_text(&mut zui::layout::TaffyLayout::default(), &mut text, size)
        .unwrap();
    let ids = block_ids(&tree);
    assert!(ids.len() >= 7);
    let bounds = tree.presented_bounds(ids[1]).unwrap();
    assert!(bounds.origin.x > 260.0);
    assert!(bounds.size.width > 500.0);
    let mut renderer = zui_render_cpu::CpuRenderer::default();
    for active in [false, true] {
        if active {
            let point = Point::new(bounds.origin.x + 25.0, bounds.origin.y + 25.0);
            tree.dispatch_input(InputEvent::PointerButton {
                button: PointerButton::Primary,
                pressed: true,
                position: Some(point),
            })
            .unwrap();
            tree.layout_with_text(&mut zui::layout::TaffyLayout::default(), &mut text, size)
                .unwrap();
            assert!(state(&mut tree, ids[1]).0);
        }
        let scene = tree.scene().unwrap();
        let pixels = renderer
            .render(
                &scene,
                Frame {
                    extent: Extent::new(1120, 760),
                    scale: 1.0,
                    background: app.background(),
                },
            )
            .unwrap();
        assert!(
            pixels
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 150 && p[1] > 150)
        );
        if let Ok(dir) = std::env::var("ZERO_NOTE_PREVIEW_DIR") {
            let path =
                std::path::Path::new(&dir).join(if active { "editing.png" } else { "preview.png" });
            let file = std::fs::File::create(path).unwrap();
            let mut encoder = png::Encoder::new(file, 1120, 760);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(pixels.pixels())
                .unwrap();
        }
    }
}

#[test]
fn switching_documents_restores_draft_and_undo_history() {
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let mut first = MarkdownEditor::new("第一篇");
    let second = MarkdownEditor::new("第二篇");
    let mut tree = Tree::from_view(first.view(&families, 1), Default::default()).unwrap();
    prepare(&mut tree, &mut text);
    let id = block_ids(&tree)[0];
    let bounds = tree.presented_bounds(id).unwrap();
    click(
        &mut tree,
        &mut text,
        Point::new(bounds.origin.x + 20.0, bounds.origin.y + 20.0),
    );
    tree.dispatch_input(key(Key::End, None, false)).unwrap();
    prepare(&mut tree, &mut text);
    let r = tree
        .dispatch_input(key(Key::Character("修改".into()), Some("修改"), false))
        .unwrap();
    for event in r.actions {
        if let Some((i, source)) = MarkdownEditor::map_action(&event) {
            first.apply(i, source);
        }
    }
    tree.reconcile(first.view(&families, 1)).unwrap();
    prepare(&mut tree, &mut text);
    assert_eq!(first.source(), "第一篇修改");
    tree.reconcile(second.view(&families, 2)).unwrap();
    prepare(&mut tree, &mut text);
    tree.reconcile(first.view(&families, 1)).unwrap();
    prepare(&mut tree, &mut text);
    let id = block_ids(&tree)[0];
    assert_eq!(state(&mut tree, id).1, "第一篇修改");
    let bounds = tree.presented_bounds(id).unwrap();
    click(
        &mut tree,
        &mut text,
        Point::new(bounds.origin.x + 20.0, bounds.origin.y + 20.0),
    );
    tree.dispatch_input(key(Key::Character("z".into()), None, true))
        .unwrap();
    prepare(&mut tree, &mut text);
    assert_eq!(state(&mut tree, id).1, "第一篇");
}

#[test]
fn source_reveals_in_place_without_field_chrome_or_separator_rows() {
    use zui::types::Color;
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let original = "**粗体** 文字\n\n\n\n下一段\n";
    let mut model = MarkdownEditor::new(original);
    assert_eq!(model.source(), original);
    let spec = block::MarkdownBlockView::new(
        "**粗体** 文字",
        &families,
        ActionId(1000),
        TextInputDraft::new(),
        &AppTheme::default(),
    );
    assert_eq!(spec.input.style.background, Color::TRANSPARENT);
    assert_eq!(spec.input.style.border, Color::TRANSPARENT);
    assert_eq!(spec.input.style.focus_border, Color::TRANSPARENT);
    let mut tree = Tree::from_view(model.view(&families, 1), Default::default()).unwrap();
    prepare(&mut tree, &mut text);
    let ids = block_ids(&tree);
    let displayed = |tree: &mut Tree, id| {
        let mut text = String::new();
        tree.update_widget::<MarkdownBlock>(id, Invalidation::None, |b| {
            text = b.test_displayed_text().into()
        })
        .unwrap();
        text
    };
    let before = tree.presented_bounds(ids[0]).unwrap();
    let next_before = tree.presented_bounds(ids[1]).unwrap();
    assert_eq!(displayed(&mut tree, ids[0]), "粗体 文字");
    click(
        &mut tree,
        &mut text,
        Point::new(before.origin.x + 15.0, before.origin.y + 15.0),
    );
    assert_eq!(displayed(&mut tree, ids[0]), "**粗体** 文字");
    assert_eq!(tree.presented_bounds(ids[0]).unwrap(), before);
    assert_eq!(tree.presented_bounds(ids[1]).unwrap(), next_before);
    assert_eq!(displayed(&mut tree, ids[1]), "下一段");
    tree.dispatch_input(InputEvent::ImePreedit {
        text: "中文".into(),
        cursor: Some((6, 6)),
    })
    .unwrap();
    prepare(&mut tree, &mut text);
    assert_eq!(
        tree.presented_bounds(ids[0]).unwrap(),
        before,
        "short preedit must not reserve extra blank rows"
    );
    tree.dispatch_input(InputEvent::ImeDisabled).unwrap();
    prepare(&mut tree, &mut text);
    click(
        &mut tree,
        &mut text,
        Point::new(next_before.origin.x + 15.0, next_before.origin.y + 15.0),
    );
    assert_eq!(displayed(&mut tree, ids[0]), "粗体 文字");
    // Newly typed trailing newlines remain editable; only original separators
    // live outside the input. Reconciliation must never trim user input.
    model.apply(0, "**修改**\n".into());
    tree.reconcile(model.view(&families, 1)).unwrap();
    prepare(&mut tree, &mut text);
    assert_eq!(state(&mut tree, ids[0]).1, "**修改**\n");
    assert_eq!(model.source(), "**修改**\n\n\n\n\n下一段\n");
}

#[test]
fn scrollbars_follow_content_overflow_after_resize() {
    use zui::app::ViewApplication;
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let (_workspace, app) = workspace_app(families);
    let mut tree = Tree::from_view(app.view(), Default::default()).unwrap();
    for (height, overflow) in [(760.0, false), (160.0, true), (1200.0, false)] {
        tree.layout_with_text(
            &mut zui::layout::TaffyLayout::default(),
            &mut text,
            Size::new(1120.0, height),
        )
        .unwrap();
        let mut pending = vec![tree.root()];
        let mut checked = 0;
        while let Some(id) = pending.pop() {
            pending.extend_from_slice(tree.children(id).unwrap());
            if matches!(tree.key(id).unwrap(), Some(zui::api::view::Key::Text(key))
                if key == "document-scroll" || key == "markdown-1")
            {
                tree.update_widget::<zui::widgets::Scroll>(id, Invalidation::None, |scroll| {
                    assert_eq!(
                        scroll.max_offset().y > 0.0,
                        overflow,
                        "scroll range must follow content overflow at height {height}"
                    );
                })
                .unwrap();
                checked += 1;
            }
        }
        assert_eq!(checked, 2);
    }
}

#[test]
fn images_load_render_resize_and_switch_to_editable_source() {
    use std::time::{Duration, Instant};
    use zui::paint::{Command, Frame, OffscreenRenderer};
    use zui::types::{Color, Extent};
    let fixture = images::tests::Fixture::new();
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let original = "# 图片预览\n\n![预览](sample%20image.png)\n\n下一段\n";
    let document = fixture.dir.join("document.md");
    std::fs::write(&document, original).unwrap();
    let mut model = crate::workspace::DocumentSession::open(document)
        .unwrap()
        .editor;
    let mut tree = Tree::from_view(model.view(&families, 1), Default::default()).unwrap();
    prepare(&mut tree, &mut text);
    let start = Instant::now();
    loop {
        tree.advance_animations(start.elapsed()).unwrap();
        prepare(&mut tree, &mut text);
        if tree
            .scene()
            .unwrap()
            .commands()
            .iter()
            .any(|c| matches!(c, Command::Image { .. }))
        {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "background image must trigger relayout"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let ids = block_ids(&tree);
    let wide = tree.presented_bounds(ids[1]).unwrap();
    let mut renderer = zui_render_cpu::CpuRenderer::default();
    let pixels = renderer
        .render(
            &tree.scene().unwrap(),
            Frame {
                extent: Extent::new(700, 600),
                scale: 1.0,
                background: Color::rgb(35, 35, 35),
            },
        )
        .unwrap();
    assert!(
        pixels
            .pixels()
            .as_chunks::<4>()
            .0
            .contains(&[220, 70, 40, 255])
    );
    if let Ok(dir) = std::env::var("ZERO_NOTE_PREVIEW_DIR") {
        let file = std::fs::File::create(std::path::Path::new(&dir).join("images.png")).unwrap();
        let mut encoder = png::Encoder::new(file, 700, 600);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(pixels.pixels())
            .unwrap();
    }
    tree.layout_with_text(
        &mut zui::layout::TaffyLayout::default(),
        &mut text,
        Size::new(360.0, 600.0),
    )
    .unwrap();
    let narrow = tree.presented_bounds(ids[1]).unwrap();
    assert!(
        narrow.size.height < wide.size.height,
        "image scales down with the editor: wide={wide:?}, narrow={narrow:?}"
    );
    prepare(&mut tree, &mut text);
    click(
        &mut tree,
        &mut text,
        Point::new(wide.origin.x + 60.0, wide.origin.y + 70.0),
    );
    assert!(state(&mut tree, ids[1]).0);
    assert_eq!(state(&mut tree, ids[1]).1, "![预览](sample%20image.png)");
    assert_eq!(
        state(&mut tree, ids[1]).2,
        0,
        "click image maps to image source start"
    );
    assert!(
        !tree
            .scene()
            .unwrap()
            .commands()
            .iter()
            .any(|c| matches!(c, Command::Image { .. }))
    );
    tree.dispatch_input(key(Key::Escape, None, false)).unwrap();
    prepare(&mut tree, &mut text);
    assert!(
        tree.scene()
            .unwrap()
            .commands()
            .iter()
            .any(|c| matches!(c, Command::Image { .. }))
    );
    assert_eq!(model.source(), original);
    // Replacing the URL cannot leave a previously decoded image on screen.
    model.apply(1, "![新的描述](missing.png)".into());
    tree.reconcile(model.view(&families, 1)).unwrap();
    prepare(&mut tree, &mut text);
    let start = Instant::now();
    loop {
        tree.advance_animations(start.elapsed()).unwrap();
        prepare(&mut tree, &mut text);
        let mut displayed = String::new();
        tree.update_widget::<MarkdownBlock>(ids[1], Invalidation::None, |b| {
            displayed = b.test_displayed_text().into()
        })
        .unwrap();
        if displayed.contains("图片加载失败") {
            assert!(displayed.contains("新的描述"));
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(
        !tree
            .scene()
            .unwrap()
            .commands()
            .iter()
            .any(|c| matches!(c, Command::Image { .. }))
    );
}

#[test]
fn split_panes_and_directory_follow_divider_position() {
    use zui::app::ViewApplication;
    fn bounds(tree: &Tree, key: &str) -> zui::types::Rect {
        let mut pending = vec![tree.root()];
        while let Some(id) = pending.pop() {
            pending.extend_from_slice(tree.children(id).unwrap());
            if matches!(tree.key(id).unwrap(), Some(zui::api::view::Key::Text(value)) if value == key)
            {
                return tree.presented_bounds(id).unwrap();
            }
        }
        panic!("missing {key}");
    }
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let (workspace, mut app) = workspace_app(families);
    for index in 8..=40 {
        std::fs::write(workspace.path().join(format!("z{index}.md")), "test").unwrap();
    }
    app.open_path(&workspace.path().join("1.md")).unwrap();
    let mut tree = Tree::from_view(app.view(), Default::default()).unwrap();
    for ratio in [0.18, 0.45, 0.25] {
        app.message(crate::Message::Split(ratio));
        tree.reconcile(app.view()).unwrap();
        tree.layout_with_text(
            &mut zui::layout::TaffyLayout::default(),
            &mut text,
            Size::new(1120.0, 760.0),
        )
        .unwrap();
        let left = bounds(&tree, "first");
        let right = bounds(&tree, "second");
        let directory = bounds(&tree, "document-tree");
        let scroll = bounds(&tree, "document-scroll");
        let editor = bounds(&tree, "markdown-1");
        assert!((left.size.width - 1112.0 * ratio).abs() < 1.0);
        assert!((right.size.width - 1112.0 * (1.0 - ratio)).abs() < 1.0);
        assert!((scroll.size.width - left.size.width).abs() < 1.0);
        assert!(
            (directory.size.width - scroll.size.width).abs() < 1.0,
            "tree rows must fill the directory viewport at ratio {ratio}"
        );
        // The fixture has forty-one visible rows. Its intrinsic height must not
        // stop at ListBox's default 240px cap inside the outer ScrollView.
        assert!(
            directory.size.height > 240.0,
            "directory content was capped"
        );
        assert!((editor.size.width - right.size.width).abs() < 1.0);
        for id in block_ids(&tree) {
            let block = tree.presented_bounds(id).unwrap();
            let expected = (editor.size.width - 32.0).min(860.0);
            assert!((block.size.width - expected).abs() < 1.0);
            assert!(
                (block.origin.x + block.size.width / 2.0
                    - editor.origin.x
                    - editor.size.width / 2.0)
                    .abs()
                    < 1.0
            );
        }
        assert!((scroll.origin.y + scroll.size.height - 760.0).abs() < 1.0);
        assert!((editor.origin.y + editor.size.height - 760.0).abs() < 1.0);
        // Resize the existing tree without rebuilding the application view.
        // Both panes must follow the viewport, even when the directory overflows.
        for height in [420.0, 1040.0, 760.0] {
            tree.layout_with_text(
                &mut zui::layout::TaffyLayout::default(),
                &mut text,
                Size::new(1120.0, height),
            )
            .unwrap();
            let resized_scroll = bounds(&tree, "document-scroll");
            let resized_editor = bounds(&tree, "markdown-1");
            assert!((resized_scroll.origin.y - scroll.origin.y).abs() < 1.0);
            assert!(
                (resized_scroll.size.height - scroll.size.height - (height - 760.0)).abs() < 1.0,
                "directory viewport must follow window height at ratio {ratio}"
            );
            assert!((resized_scroll.origin.y + resized_scroll.size.height - height).abs() < 1.0);
            assert!((resized_editor.origin.y + resized_editor.size.height - height).abs() < 1.0);
        }
    }
}

#[test]
fn theme_reconciliation_updates_markdown_without_resetting_edits() {
    use zui::paint::Command;
    use zui::types::Color;
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let model = MarkdownEditor::new("[链接](https://example.com)\n\n第二段");
    let mut tree = Tree::from_view(model.view(&families, 1), Default::default()).unwrap();
    prepare(&mut tree, &mut text);
    let mut custom = AppTheme::light();
    custom.markdown.link = Color::rgb(18, 52, 86);
    custom
        .ui
        .set_color(zui::theme::ColorRole::Text, Color::rgb(101, 67, 33));
    tree.reconcile(model.view_themed(&families, 1, &custom))
        .unwrap();
    prepare(&mut tree, &mut text);
    assert!(
        tree.scene()
            .unwrap()
            .commands()
            .iter()
            .any(|command| matches!(command,
        Command::Glyphs { color, .. } if *color == Color::rgb(18,52,86)))
    );
    let id = block_ids(&tree)[1];
    let bounds = tree.presented_bounds(id).unwrap();
    click(
        &mut tree,
        &mut text,
        Point::new(bounds.origin.x + 10.0, bounds.origin.y + 10.0),
    );
    tree.dispatch_input(key(Key::End, None, false)).unwrap();
    tree.dispatch_input(key(Key::Character("新".into()), Some("新"), false))
        .unwrap();
    prepare(&mut tree, &mut text);
    let before = state(&mut tree, id);
    assert!(before.1.ends_with('新'));
    tree.reconcile(model.view(&families, 1)).unwrap();
    prepare(&mut tree, &mut text);
    assert_eq!(state(&mut tree, id), before);
    tree.dispatch_input(key(Key::Character("z".into()), None, true))
        .unwrap();
    prepare(&mut tree, &mut text);
    assert_eq!(state(&mut tree, id).1, "第二段");
}

#[test]
fn empty_start_and_workspace_switch_do_not_reuse_old_document_buffers() {
    use zui::app::ViewApplication;
    let mut text = zui::text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let empty = crate::NoteApp::new(families.clone());
    assert!(empty.documents.is_empty());
    assert!(empty.sessions.is_empty());
    let mut tree = Tree::from_view(empty.view(), Default::default()).unwrap();
    prepare(&mut tree, &mut text);
    assert!(block_ids(&tree).is_empty());
    let (_dir, mut app) = workspace_app(families);
    tree.reconcile(app.view()).unwrap();
    prepare(&mut tree, &mut text);
    let old = block_ids(&tree)[0];
    let bounds = tree.presented_bounds(old).unwrap();
    click(
        &mut tree,
        &mut text,
        Point::new(bounds.origin.x + 10.0, bounds.origin.y + 10.0),
    );
    tree.dispatch_input(key(Key::Character("旧".into()), Some("旧"), false))
        .unwrap();
    let other = tempfile::tempdir().unwrap();
    std::fs::write(other.path().join("1.md"), "新工作区正文").unwrap();
    app.open_path(&other.path().join("1.md")).unwrap();
    tree.reconcile(app.view()).unwrap();
    prepare(&mut tree, &mut text);
    let current = block_ids(&tree)[0];
    assert_ne!(old, current);
    assert_eq!(state(&mut tree, current).1, "新工作区正文");
}
