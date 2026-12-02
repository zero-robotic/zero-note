use super::*;
use block::MarkdownBlock;
use zui_api::{event::*, widget::Invalidation};
use zui_core::Tree;
use zui_types::{Point, Size};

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
fn prepare(tree: &mut Tree, text: &mut zui_text::ParleyText) {
    tree.layout_with_text(
        &mut zui_layout::TaffyLayout::default(),
        text,
        Size::new(700.0, 600.0),
    )
    .unwrap();
}
fn block_ids(tree: &Tree) -> Vec<zui_types::NodeId> {
    let mut result = Vec::new();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        if matches!(tree.key(id).unwrap(), Some(zui_api::view::Key::Number(_))) {
            result.push(id);
        }
        pending.extend(tree.children(id).unwrap().iter().rev());
    }
    result
}
fn state(tree: &mut Tree, id: zui_types::NodeId) -> (bool, String, usize, bool) {
    let mut result = None;
    tree.update_widget::<MarkdownBlock>(id, Invalidation::None, |b| result = Some(b.test_state()))
        .unwrap();
    result.unwrap()
}
fn click(tree: &mut Tree, text: &mut zui_text::ParleyText, point: Point) {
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
    let mut text = zui_text::ParleyText::with_system_fonts(Default::default());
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
    editor.apply(1, "修改 **加粗**\n".into());
    assert_eq!(editor.source(), "# 标题\n\n修改 **加粗**\n");
}

#[test]
fn full_window_layout_and_cpu_render() {
    use zui_app::ViewApplication;
    use zui_paint::{Frame, OffscreenRenderer};
    use zui_types::Extent;
    let mut text = zui_text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[]).unwrap();
    let app = crate::NoteApp::new(families);
    let mut tree = Tree::from_view(app.view(), Default::default()).unwrap();
    let size = Size::new(1120.0, 760.0);
    tree.layout_with_text(&mut zui_layout::TaffyLayout::default(), &mut text, size)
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
            tree.layout_with_text(&mut zui_layout::TaffyLayout::default(), &mut text, size)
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
    let mut text = zui_text::ParleyText::with_system_fonts(Default::default());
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
