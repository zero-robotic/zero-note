mod block;
mod images;
mod markdown;

use crate::theme::AppTheme;
use block::MarkdownBlockView;
use zui_api::{
    action::{ActionEvent, ActionId},
    layout::Dimension,
    view::View,
};
use zui_types::Size;
use zui_widgets::{ScrollView, TextInputDraft, TextInputEvent, column};

const BLOCK_ACTION: u64 = 1000;

pub struct MarkdownEditor {
    blocks: Vec<String>,
    // Original block separators are storage syntax, not empty editable rows.
    separators: Vec<String>,
    drafts: Vec<TextInputDraft>,
    images: images::ImageCache,
}
impl MarkdownEditor {
    pub fn new(source: &str) -> Self {
        let (blocks, separators): (Vec<_>, Vec<_>) = markdown::blocks(source)
            .into_iter()
            .map(|block| {
                let content = block.trim_end_matches(['\r', '\n']);
                (content.to_owned(), block[content.len()..].to_owned())
            })
            .unzip();
        let drafts = blocks.iter().map(|_| TextInputDraft::new()).collect();
        Self {
            blocks,
            separators,
            drafts,
            images: images::ImageCache::default(),
        }
    }
    #[allow(
        dead_code,
        reason = "Preserve source export independently of status text"
    )]
    pub fn source(&self) -> String {
        self.blocks.iter().zip(&self.separators).fold(
            String::new(),
            |mut source, (block, separator)| {
                source.push_str(block);
                source.push_str(separator);
                source
            },
        )
    }
    pub fn apply(&mut self, index: usize, source: String) {
        if let Some(block) = self.blocks.get_mut(index) {
            *block = source;
        }
    }
    pub fn map_action(event: &ActionEvent) -> Option<(usize, String)> {
        let index = event.action.id.0.checked_sub(BLOCK_ACTION)? as usize;
        match event.action.payload::<TextInputEvent>() {
            Some(TextInputEvent::Changed(source)) => Some((index, source.clone())),
            _ => None,
        }
    }
    #[cfg(test)]
    pub fn view(&self, families: &[String], document_id: u64) -> View {
        self.view_themed(families, document_id, &AppTheme::default())
    }
    pub fn view_themed(&self, families: &[String], document_id: u64, theme: &AppTheme) -> View {
        let content = column(self.blocks.iter().enumerate().map(|(i, source)| {
            let mut view = View::new(
                MarkdownBlockView::new(
                    source,
                    families,
                    ActionId(BLOCK_ACTION + i as u64),
                    self.drafts[i].clone(),
                    theme,
                )
                .with_images(self.images.clone()),
            )
            .keyed(i as u64);
            view.style.width = Dimension::Percent(1.0);
            view.style.min_width = Dimension::Length(0.0);
            view.style.shrink = 0.0;
            view
        }))
        .style(|s| {
            s.gap = Size::new(0.0, 6.0);
            s.width = Dimension::Percent(1.0);
            s.min_width = Dimension::Length(0.0);
        })
        .build();
        ScrollView::vertical(content)
            .keyed(format!("markdown-{document_id}"))
            .style(|s| {
                s.grow = 1.0;
                s.width = Dimension::Percent(1.0);
                s.min_width = Dimension::Length(0.0);
                s.basis = Dimension::Length(0.0);
                s.min_height = Dimension::Length(0.0);
            })
            .build()
    }
}

pub const WELCOME: &str = "# 欢迎使用 Zero Note\n\n这是你的 **Markdown 编辑器**。点击这段文字，便会显示源码；点击其他段落后，这里恢复渲染效果。\n\n## 写下你的想法\n\n你可以使用 **粗体**、*斜体*、~~删除线~~ 和 `行内代码`，也可以编写 [链接](https://example.com)。\n\n- 点击标题可以修改标题源码\n- 点击列表可以编辑整个列表\n- 按 Escape 收起源码，Tab 切换到下一块\n\n> 灵感值得被记录。中文输入、复制粘贴和块内撤销由 ZUI 提供。\n\n```rust\nfn main() {\n    println!(\"Hello, Zero Note!\");\n}\n```\n\n在这里继续书写……\n";

#[cfg(test)]
mod tests;
