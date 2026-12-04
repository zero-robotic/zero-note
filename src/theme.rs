//! Application-owned color tokens, independent of settings UI and persistence.
use zui::theme::{ColorRole, Theme};
use zui::types::Color;
use zui::widgets::{TextInputStyle, TreeView};

#[derive(Clone, Debug, PartialEq)]
pub struct MarkdownColors {
    pub link: Color,
    pub quote: Color,
    pub code_background: Color,
    pub inline_code_background: Color,
    pub inline_code_text: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppTheme {
    pub ui: Theme,
    pub markdown: MarkdownColors,
    pub selection: Color,
    pub selection_text: Color,
    pub caret: Color,
}
impl Default for AppTheme {
    fn default() -> Self {
        Self::dark()
    }
}
impl AppTheme {
    pub fn dark() -> Self {
        Self::preset(false)
    }
    #[allow(dead_code, reason = "Preset API for the future settings page")]
    pub fn light() -> Self {
        Self::preset(true)
    }

    fn preset(light: bool) -> Self {
        let ui = if light {
            Theme::desktop_light()
        } else {
            Theme::desktop_dark()
        };
        let markdown = if light {
            MarkdownColors {
                link: Color::rgb(0, 92, 184),
                quote: Color::rgb(90, 105, 120),
                code_background: Color::rgb(226, 231, 238),
                inline_code_background: Color::rgb(219, 226, 235),
                inline_code_text: Color::rgb(130, 73, 15),
            }
        } else {
            MarkdownColors {
                link: Color::rgb(113, 177, 255),
                quote: Color::rgb(160, 175, 196),
                code_background: Color::rgb(34, 43, 57),
                inline_code_background: Color::rgb(45, 55, 72),
                inline_code_text: Color::rgb(227, 182, 126),
            }
        };
        Self {
            selection: ui.selection_background(),
            selection_text: ui.selection_foreground(),
            caret: ui.color(ColorRole::Accent),
            ui,
            markdown,
        }
    }
    pub fn input_style(&self) -> TextInputStyle {
        let mut style = TextInputStyle::from_theme(&self.ui);
        // Inline editing has no field chrome, regardless of the selected palette.
        style.background = Color::TRANSPARENT;
        style.border = Color::TRANSPARENT;
        style.focus_border = Color::TRANSPARENT;
        style.invalid_border = Color::TRANSPARENT;
        style.selection = self.selection;
        style.caret = self.caret;
        style
    }
    pub fn style_tree(&self, tree: &mut TreeView) {
        for colors in [
            &mut tree.list.style.normal,
            &mut tree.list.style.hovered,
            &mut tree.list.style.pressed,
        ] {
            colors.selected_background = self.selection;
            colors.selected_text = self.selection_text;
        }
    }
}
