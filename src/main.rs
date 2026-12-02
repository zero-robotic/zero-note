mod editor;
mod theme;
mod workspace;

use theme::AppTheme;

use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    path::{Path, PathBuf},
    time::Duration,
};
use zui_api::{
    action::{ActionEvent, ActionId},
    event::{InputEvent, Key},
    layout::{Dimension, Edges},
    view::View,
};
use zui_app::{Backend, ViewAction, ViewApplication, WidgetHost};
use zui_platform::{WindowConfig, WindowEvent, WindowMetrics};
use zui_theme::{ColorRole, TypeRole};
use zui_types::{Color, Size};
use zui_widgets::{
    ButtonActivated, ButtonView, ScrollView, SplitAxis, SplitterChanged, SplitterView, TextView,
    TreeEvent, TreeItem, TreeItemId, TreeView, column, row,
};

const TREE: ActionId = ActionId(1);
const SPLIT: ActionId = ActionId(2);
const OPEN_FOLDER: ActionId = ActionId(3);
const OPEN_FILE: ActionId = ActionId(4);
const SAVE: ActionId = ActionId(5);
const INSERT_IMAGE: ActionId = ActionId(6);

struct NoteApp {
    theme: AppTheme,
    families: Vec<String>,
    documents: Vec<TreeItem>,
    expanded: BTreeSet<TreeItemId>,
    selected: Option<TreeItemId>,
    ratio: f64,
    workspace: Option<workspace::Workspace>,
    sessions: BTreeMap<u64, workspace::DocumentSession>,
    workspace_generation: u64,
}

enum Message {
    Tree(TreeEvent),
    Split(f64),
    Edit(usize, String),
    OpenFolder,
    OpenFile,
    Save,
    InsertImage,
}

impl NoteApp {
    fn new(families: Vec<String>) -> Self {
        Self {
            theme: AppTheme::default(),
            families,
            documents: Vec::new(),
            expanded: BTreeSet::new(),
            selected: None,
            ratio: 0.25,
            workspace: None,
            sessions: BTreeMap::new(),
            workspace_generation: 0,
        }
    }

    fn open_path(&mut self, path: &Path) -> Result<(), String> {
        let (workspace, selected) = workspace::Workspace::open(path)?;
        // Read the explicitly opened file before replacing the existing workspace.
        let session = selected
            .map(|id| {
                workspace::DocumentSession::open(workspace.files[&id].clone())
                    .map(|session| (id, session))
            })
            .transpose()?;
        self.documents = workspace.tree.clone();
        self.expanded = BTreeSet::from([TreeItemId(0)]);
        self.workspace = Some(workspace);
        self.sessions.clear();
        self.selected = None;
        self.workspace_generation += 1;
        if let Some((id, session)) = session {
            self.sessions.insert(id, session);
            self.select_document(TreeItemId(id))?;
        }
        Ok(())
    }
    fn select_document(&mut self, id: TreeItemId) -> Result<(), String> {
        let Some(path) = self.workspace.as_ref().and_then(|w| w.files.get(&id.0)) else {
            return Ok(());
        };
        if let std::collections::btree_map::Entry::Vacant(entry) = self.sessions.entry(id.0) {
            entry.insert(workspace::DocumentSession::open(path.clone())?);
        }
        fn expand(
            items: &[TreeItem],
            target: TreeItemId,
            expanded: &mut BTreeSet<TreeItemId>,
        ) -> bool {
            for item in items {
                if item.id == target {
                    return true;
                }
                if expand(&item.children, target, expanded) {
                    expanded.insert(item.id);
                    return true;
                }
            }
            false
        }
        expand(&self.documents, id, &mut self.expanded);
        self.selected = Some(id);
        Ok(())
    }
    fn show_error(error: impl AsRef<str>) {
        rfd::MessageDialog::new()
            .set_title("Zero Note")
            .set_description(error.as_ref())
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
    fn confirm_unsaved(&mut self) -> bool {
        let dirty: Vec<_> = self
            .sessions
            .values()
            .filter(|s| s.dirty())
            .map(|s| s.path.display().to_string())
            .collect();
        if dirty.is_empty() {
            return true;
        }
        let result = rfd::MessageDialog::new()
            .set_title("保存未保存的文档？")
            .set_description(format!("以下文档有未保存的修改：\n{}", dirty.join("\n")))
            .set_buttons(rfd::MessageButtons::YesNoCancelCustom(
                "保存全部".into(),
                "放弃更改".into(),
                "取消".into(),
            ))
            .show();
        match result {
            rfd::MessageDialogResult::Yes => self.save_all(),
            rfd::MessageDialogResult::No => true,
            rfd::MessageDialogResult::Custom(value) if value == "保存全部" => self.save_all(),
            rfd::MessageDialogResult::Custom(value) if value == "放弃更改" => true,
            _ => false,
        }
    }
    fn save_all(&mut self) -> bool {
        for session in self.sessions.values_mut() {
            if let Err(error) = session.save() {
                Self::show_error(error);
                return false;
            }
        }
        true
    }
    fn choose_path(&mut self, folder: bool) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(workspace) = &self.workspace {
            dialog = dialog.set_directory(&workspace.root);
        }
        let path = if folder {
            dialog.set_title("打开笔记文件夹").pick_folder()
        } else {
            dialog
                .add_filter("Markdown", &["md", "markdown"])
                .pick_file()
        };
        let Some(path) = path else {
            return;
        };
        if !folder
            && let Ok(path) = std::fs::canonicalize(&path)
            && let Some(id) = self
                .workspace
                .as_ref()
                .and_then(|w| w.files.iter().find(|(_, p)| **p == path).map(|(id, _)| *id))
        {
            if let Err(error) = self.select_document(TreeItemId(id)) {
                Self::show_error(error);
            }
            return;
        }
        if self.confirm_unsaved()
            && let Err(error) = self.open_path(&path)
        {
            Self::show_error(error);
        }
    }
    fn button(&self, label: &str, action: ActionId, disabled: bool) -> View {
        let mut button = ButtonView::themed(&self.theme.ui, label, self.families.clone(), action);
        button.disabled = disabled;
        View::new(button)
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

    fn selected_title(&self) -> String {
        self.selected
            .and_then(|id| self.sessions.get(&id.0))
            .map(|session| {
                let name = session
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy();
                format!("{name}{}", if session.dirty() { " *" } else { "" })
            })
            .unwrap_or_else(|| "选择一篇文档".into())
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
            row([
                self.button("打开文件夹", OPEN_FOLDER, false),
                self.button("打开文件", OPEN_FILE, false),
            ])
            .style(|s| {
                s.gap = Size::new(4.0, 0.0);
                s.wrap = true;
            })
            .build(),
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
        let active = self
            .selected
            .and_then(|id| self.sessions.get(&id.0).map(|session| (id, session)));
        let content =
            if let Some((id, session)) = active {
                session
                    .editor
                    .view_themed(&self.families, id.0, &self.theme)
            } else {
                self.label(if self.workspace.is_some() {
                "从左侧选择 Markdown 文档。空文件夹可先在本地创建 .md 文件，再重新打开文件夹。"
            } else { "打开一个本地文件夹，或直接打开 Markdown 文件开始编辑。" },TypeRole::Body)
            };
        let editor = column([
            self.label(self.selected_title(), TypeRole::Heading),
            row([
                self.button("保存", SAVE, active.is_none()),
                self.button("插入图片", INSERT_IMAGE, active.is_none()),
            ])
            .style(|s| s.gap = Size::new(6.0, 0.0))
            .build(),
            content,
        ])
        .keyed(format!("editor-workspace-{}", self.workspace_generation))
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
            OPEN_FOLDER if event.action.payload::<ButtonActivated>().is_some() => {
                Some(Message::OpenFolder)
            }
            OPEN_FILE if event.action.payload::<ButtonActivated>().is_some() => {
                Some(Message::OpenFile)
            }
            SAVE if event.action.payload::<ButtonActivated>().is_some() => Some(Message::Save),
            INSERT_IMAGE if event.action.payload::<ButtonActivated>().is_some() => {
                Some(Message::InsertImage)
            }
            _ => editor::MarkdownEditor::map_action(event)
                .map(|(i, source)| Message::Edit(i, source)),
        }
    }

    fn message(&mut self, message: Message) -> ViewAction {
        match message {
            Message::Tree(TreeEvent::Selected(id)) => {
                if let Err(error) = self.select_document(id) {
                    Self::show_error(error);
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
            Message::OpenFolder => self.choose_path(true),
            Message::OpenFile => self.choose_path(false),
            Message::Save => {
                if let Some(session) = self.selected.and_then(|id| self.sessions.get_mut(&id.0))
                    && let Err(error) = session.save()
                {
                    Self::show_error(error);
                }
            }
            Message::InsertImage => {
                if let Some(session) = self.selected.and_then(|id| self.sessions.get_mut(&id.0))
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("插入图片")
                        .add_filter("图片", &["png", "jpg", "jpeg", "gif", "webp", "bmp"])
                        .pick_file()
                    && let Err(error) = session.import_image(&path)
                {
                    Self::show_error(error);
                }
            }
            Message::Edit(index, source) => {
                if let Some(session) = self.selected.and_then(|id| self.sessions.get_mut(&id.0)) {
                    session.editor.apply(index, source);
                }
            }
        }
        ViewAction::rebuild()
    }

    fn update(&mut self, event: WindowEvent, _: WindowMetrics, _: Duration) -> ViewAction {
        if event == WindowEvent::CloseRequested {
            return if self.confirm_unsaved() {
                ViewAction::exit()
            } else {
                ViewAction::rebuild()
            };
        }
        if let WindowEvent::Input(InputEvent::Key(key)) = event
            && key.pressed
            && !key.repeat
            && !key.modifiers.alt
            && (key.modifiers.control || key.modifiers.super_key)
            && let Key::Character(letter) = key.key
        {
            match letter.to_ascii_lowercase().as_str() {
                "s" => return self.message(Message::Save),
                "o" => {
                    return self.message(if key.modifiers.shift {
                        Message::OpenFolder
                    } else {
                        Message::OpenFile
                    });
                }
                "q" => {
                    return if self.confirm_unsaved() {
                        ViewAction::exit()
                    } else {
                        ViewAction::rebuild()
                    };
                }
                _ => {}
            }
        }
        ViewAction::default()
    }

    fn background(&self) -> Color {
        self.theme.ui.color(ColorRole::Background)
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1).peekable();
    let backend = Backend::from_args(&mut args)?;
    let mut path: Option<PathBuf> = None;
    if let Some(arg) = args.next() {
        if arg != "--open" {
            return Err(
                format!("未知参数：{arg}；用法：[cpu|gpu] [--open 文件夹或Markdown路径]").into(),
            );
        }
        path = Some(args.next().ok_or("--open 后需要文件或目录路径")?.into());
    }
    if args.next().is_some() {
        return Err("多余的启动参数".into());
    }
    let mut text = zui_text::ParleyText::with_system_fonts(Default::default());
    let families = text.resolve_families(&[])?;
    let mut app = NoteApp::new(families);
    if let Some(path) = path {
        app.open_path(&path)?;
    }
    let host = WidgetHost::new(
        app,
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
