mod block;
mod images;
mod markdown;

use crate::theme::AppTheme;
use block::MarkdownBlockView;
use zui::api::{
    action::{ActionEvent, ActionId},
    layout::{Align, Dimension, Edges},
    view::View,
};
use zui::types::Size;
use zui::widgets::{ScrollView, TextInputDraft, TextInputEvent, column};

/// Shared horizontal geometry for the document heading and editable body.
pub fn centered(mut content: View) -> View {
    content.style.width = Dimension::Percent(1.0);
    content.style.max_width = Dimension::Length(860.0);
    content.style.min_width = Dimension::Length(0.0);
    column([content])
        .style(|s| {
            s.width = Dimension::Percent(1.0);
            s.min_width = Dimension::Length(0.0);
            s.align = Align::Center;
            s.padding = Edges {
                left: 16.0,
                right: 16.0,
                top: 0.0,
                bottom: 0.0,
            };
            s.shrink = 0.0;
        })
        .build()
}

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
    pub fn with_image_base(mut self, base: std::path::PathBuf) -> Self {
        self.images = images::ImageCache::new(base);
        self
    }
    pub fn append(&mut self, source: &str) {
        if let Some(separator) = self.separators.last_mut() {
            separator.push_str("\n\n");
        }
        self.blocks.push(source.to_owned());
        self.separators.push(String::new());
        self.drafts.push(TextInputDraft::new());
    }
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
        ScrollView::vertical(centered(content))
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

#[cfg(test)]
mod tests;

pub(crate) fn validate_image(bytes: &[u8]) -> Result<(), String> {
    images::decode(bytes).map(|_| ())
}
