mod editor;
mod theme;

use theme::AppTheme;

use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    time::Duration,
};
use zui_api::{
    action::{ActionEvent, ActionId},
    layout::{Dimension, Edges},
    view::View,
};
use zui_app::{Backend, ViewAction, ViewApplication, WidgetHost};
use zui_platform::{WindowConfig, WindowEvent, WindowMetrics};
use zui_theme::{ColorRole, TypeRole};
use zui_types::{Color, Size};
use zui_widgets::{
    ScrollView, SplitAxis, SplitterChanged, SplitterView, TextView, TreeEvent, TreeItem,
    TreeItemId, TreeView, column,
};

const TREE: ActionId = ActionId(1);
const SPLIT: ActionId = ActionId(2);

struct NoteApp {
    theme: AppTheme,
    families: Vec<String>,
    documents: Vec<TreeItem>,
    expanded: BTreeSet<TreeItemId>,
    selected: Option<TreeItemId>,
    ratio: f64,
    editors: BTreeMap<u64, editor::MarkdownEditor>,
}

enum Message {
    Tree(TreeEvent),
    Split(f64),
    Edit(usize, String),
}

impl NoteApp {
    fn new(families: Vec<String>) -> Self {
        let mut guide = TreeItem::new(TreeItemId(2), "使用指南");
        guide.children = vec![
            TreeItem::new(TreeItemId(3), "快速开始.md"),
            TreeItem::new(TreeItemId(4), "Markdown 语法.md"),
        ];
        let mut notes = TreeItem::new(TreeItemId(5), "笔记");
        notes.children = vec![TreeItem::new(TreeItemId(6), "灵感记录.md")];
        let mut root = TreeItem::new(TreeItemId(0), "我的文档");
        root.children = vec![TreeItem::new(TreeItemId(1), "欢迎.md"), guide, notes];
        Self {
            theme: AppTheme::default(),
            families,
            documents: vec![root],
            expanded: BTreeSet::from([TreeItemId(0), TreeItemId(2), TreeItemId(5)]),
            selected: Some(TreeItemId(1)),
            ratio: 0.25,
            editors: BTreeMap::from([
                (1, editor::MarkdownEditor::new(editor::WELCOME)),
                (
                    3,
                    editor::MarkdownEditor::new(
                        "# 快速开始\n\n点击任意段落即可编辑 Markdown 源码。\n\n切换到其他块时，当前块会恢复渲染。\n",
                    ),
                ),
                (
                    4,
                    editor::MarkdownEditor::new(
                        "# Markdown 语法\n\n## 二级标题\n\n**粗体**、*斜体*、`代码`、~~删除线~~\n\n1. 第一项\n2. 第二项\n\n## 图片示例\n\n下面是 Zero Note 的界面截图。点击图片可以编辑 Markdown 源码，按 Escape 恢复图片预览。\n\n![Zero Note 编辑器界面](assets/editor-preview.png)\n",
                    ),
                ),
                (
                    6,
                    editor::MarkdownEditor::new("# 灵感记录\n\n从这里开始写下你的想法……\n"),
                ),
            ]),
        }
    }

    /// Called by settings actions; reconciliation retains editor drafts and history.
    #[allow(
        dead_code,
        reason = "Theme application API for the future settings page"
    )]
    pub fn set_theme(&mut self, theme: AppTheme) -> ViewAction {
        self.theme = theme;
        ViewAction::rebuild()
    }

    fn selected_title(&self) -> &str {
        fn find(items: &[TreeItem], id: TreeItemId) -> Option<&str> {
            items.iter().find_map(|item| {
                if item.id == id {
                    Some(item.label.as_str())
                } else {
                    find(&item.children, id)
                }
            })
        }
        self.selected
            .and_then(|id| find(&self.documents, id))
            .unwrap_or("选择一篇文档")
    }

    fn label(&self, text: impl Into<String>, role: TypeRole) -> View {
        View::new(TextView::themed(
            &self.theme.ui,
            text,
            self.families.clone(),
            role,
        ))
    }
}

impl ViewApplication for NoteApp {
    type Message = Message;

    fn view(&self) -> View {
        let theme = &self.theme.ui;
        let mut tree = TreeView::themed(
            theme,
            self.documents.clone(),
            self.families.clone(),
            self.selected,
            TREE,
        );
        self.theme.style_tree(&mut tree);
        tree.expanded = self.expanded.clone();
        // The outer ScrollView owns scrolling for the full directory tree.
        tree.list.scrollbar = None;
        let mut directory = tree
            .build()
            .expect("unique document IDs")
            .keyed("document-tree");
        directory.style.width = Dimension::Percent(1.0);
        directory.style.min_width = Dimension::Length(0.0);
        let sidebar = column([
            self.label("ZERO NOTE", TypeRole::Heading),
            self.label("文档目录 · 示例工作区", TypeRole::Caption),
            ScrollView::vertical(directory)
                .keyed("document-scroll")
                .style(|s| {
                    s.grow = 1.0;
                    s.basis = Dimension::Length(0.0);
                    s.width = Dimension::Percent(1.0);
                    s.min_width = Dimension::Length(0.0);
                    s.min_height = Dimension::Length(0.0);
                })
                .build(),
        ])
        .background(theme.color(ColorRole::Surface))
        .style(|s| {
            s.padding = Edges::all(8.0);
            s.gap = Size::new(0.0, 12.0);
            s.height = Dimension::Percent(1.0);
            s.width = Dimension::Percent(1.0);
            s.min_width = Dimension::Length(0.0);
            s.min_height = Dimension::Length(0.0);
        })
        .build();
        let editor = column([
            self.label(self.selected_title(), TypeRole::Heading),
            self.editors[&self.selected.unwrap_or(TreeItemId(1)).0].view_themed(
                &self.families,
                self.selected.unwrap_or(TreeItemId(1)).0,
                &self.theme,
            ),
        ])
        .background(theme.color(ColorRole::Background))
        .style(|s| {
            s.padding = Edges::all(8.0);
            s.gap = Size::new(0.0, 8.0);
            s.height = Dimension::Percent(1.0);
            s.width = Dimension::Percent(1.0);
            s.min_width = Dimension::Length(0.0);
            s.min_height = Dimension::Length(0.0);
        })
        .build();
        let mut splitter = SplitterView::themed(theme, self.ratio, SplitAxis::Horizontal, SPLIT);
        splitter.min_ratio = 0.18;
        splitter.max_ratio = 0.45;
        let mut view = splitter.build(sidebar, editor);
        view.style.width = Dimension::Percent(1.0);
        view.style.height = Dimension::Percent(1.0);
        view
    }

    fn map_action(&self, event: &ActionEvent) -> Option<Message> {
        match event.action.id {
            TREE => event
                .action
                .payload::<TreeEvent>()
                .copied()
                .map(Message::Tree),
            SPLIT => event
                .action
                .payload::<SplitterChanged>()
                .map(|change| Message::Split(change.ratio)),
            _ => editor::MarkdownEditor::map_action(event)
                .map(|(i, source)| Message::Edit(i, source)),
        }
    }

    fn message(&mut self, message: Message) -> ViewAction {
        match message {
            Message::Tree(TreeEvent::Selected(id)) => {
                if self.editors.contains_key(&id.0) {
                    self.selected = Some(id);
                }
            }
            Message::Tree(TreeEvent::Expansion { id, expanded }) => {
                if expanded {
                    self.expanded.insert(id);
                } else {
                    self.expanded.remove(&id);
                }
            }
            Message::Split(ratio) => self.ratio = ratio.clamp(0.18, 0.45),
            Message::Edit(index, source) => {
                if let Some(editor) = self.selected.and_then(|id| self.editors.get_mut(&id.0)) {
                    editor.apply(index, source);
                }
            }
        }
        ViewAction::rebuild()
    }

    fn update(&mut self, _: WindowEvent, _: WindowMetrics, _: Duration) -> ViewAction {
        ViewAction::default()
    }

    fn background(&self) -> Color {
        self.theme.ui.color(ColorRole::Background)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let backend = Backend::from_args(&mut args)?;
    if let Some(arg) = args.next() {
        return Err(format!("未知参数：{arg}；可选参数：cpu 或 gpu").into());
    }
    let mut text = zui_text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[])?;
    let host = WidgetHost::new(
        NoteApp::new(families),
        zui_layout::TaffyLayout::default(),
        text,
        Default::default(),
    )?
    .with_clipboard(zui_app::clipboard::NativeClipboard::default());
    zui_app::run(
        WindowConfig {
            title: "Zero Note · Markdown".into(),
            size: Size::new(1120.0, 760.0),
            ..Default::default()
        },
        backend,
        host,
    )?;
    Ok(())
}
