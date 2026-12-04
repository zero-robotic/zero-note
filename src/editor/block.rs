//! Persistent source editor with a rich preview when unfocused.
//! Input, IME, clipboard and history are delegated to ZUI's public Widget API.
use super::{
    images::{ImageCache, ImageState},
    markdown::{Projection, project, project_with_images},
};
use crate::theme::AppTheme;
use std::time::Duration;
use zui::api::{
    action::ActionId,
    clipboard::UnavailableClipboard,
    event::*,
    layout::{AvailableSpace, LayoutError},
    text::{InteractiveTextLayout, RichTextLayout, RichTextRequest, TextRequest, TextWidth},
    view::ViewSpec,
    widget::*,
};
use zui::paint::Painter;
use zui::types::{Affine, Point, Rect, Size};
use zui::widgets::{TextInput, TextInputDraft, TextInputView};

#[derive(Clone)]
pub struct MarkdownBlockView {
    pub input: TextInputView,
    images: ImageCache,
    theme: AppTheme,
}
impl MarkdownBlockView {
    pub fn new(
        source: &str,
        families: &[String],
        action: ActionId,
        draft: TextInputDraft,
        theme: &AppTheme,
    ) -> Self {
        let mut input =
            TextInputView::themed(&theme.ui, source, families.to_vec(), action).with_draft(draft);
        input.style = theme.input_style();
        input.multiline = true;
        input.wrap = true;
        input.visible_lines = 1;
        input.text_style.font_size = 17.0;
        input.text_style.line_height = 1.6;
        input.style.padding_x = 4;
        input.style.padding_y = 6;
        if let Some(size) = project(source, &theme.markdown)
            .rich
            .spans()
            .first()
            .and_then(|span| span.style.font_size)
        {
            input.text_style.font_size = size;
        }
        input.placeholder = "输入 Markdown…".into();
        Self {
            input,
            images: ImageCache::default(),
            theme: theme.clone(),
        }
    }
    pub fn with_images(mut self, images: ImageCache) -> Self {
        self.images = images;
        self
    }
}

pub struct MarkdownBlock {
    spec: MarkdownBlockView,
    input: TextInput,
    active: bool,
    preview_width: f64,
    projection: Projection,
    preview: Option<RichTextLayout>,
    source_layout: Option<InteractiveTextLayout>,
    composition_text: Option<String>,
}
impl ViewSpec for MarkdownBlockView {
    type Widget = MarkdownBlock;
    fn build(&self) -> MarkdownBlock {
        MarkdownBlock {
            spec: self.clone(),
            input: self.input.build(),
            active: false,
            preview_width: 640.0,
            projection: project_with_images(&self.input.text, 640.0, &self.theme.markdown, |url| {
                Some(self.images.get(url))
            }),
            preview: None,
            source_layout: None,
            composition_text: None,
        }
    }
    fn update(&self, block: &mut MarkdownBlock) -> Invalidation {
        let invalidation = self.input.update(&mut block.input);
        let changed = self.input != block.spec.input || self.theme != block.spec.theme;
        block.spec = self.clone();
        if changed {
            block.refresh_projection();
            Invalidation::Layout
        } else {
            invalidation
        }
    }
}
impl MarkdownBlock {
    fn refresh_projection(&mut self) {
        let source = self.input.text().unwrap_or(&self.spec.input.text);
        self.projection = if self.active {
            project(source, &self.spec.theme.markdown)
        } else {
            project_with_images(
                source,
                self.preview_width,
                &self.spec.theme.markdown,
                |url| Some(self.spec.images.get(url)),
            )
        };
        self.preview = None;
        self.source_layout = None;
    }
    fn resize_preview(&mut self, width: f64) {
        let width = (width - 2.0 * self.spec.input.style.padding_x as f64).max(1.0);
        if self.preview_width == width {
            return;
        }
        self.preview_width = width;
        if !self.active {
            // Keep one image snapshot throughout measurement/preparation. Only
            // animate accepts completed loads and invalidates the measured size.
            let states = &self.projection.images;
            self.projection = project_with_images(
                self.input.text().unwrap_or(&self.spec.input.text),
                width,
                &self.spec.theme.markdown,
                |url| {
                    states
                        .iter()
                        .find(|(key, _)| key == url)
                        .map(|(_, state)| state.clone())
                },
            );
            self.preview = None;
        }
    }
    fn content_width(&self, width: f64) -> TextWidth {
        TextWidth::AtMost((width as f32 - 2.0 * self.spec.input.style.padding_x as f32).max(1.0))
    }
    fn handle(
        &mut self,
        mut context: EventContext,
        event: &WidgetEvent,
        services: &mut EventServices<'_>,
    ) -> EventResponse {
        if matches!(event, WidgetEvent::Input(InputEvent::Scroll(_))) {
            // The document ScrollView owns scrolling, not each paragraph.
            return EventResponse::default();
        }
        if let WidgetEvent::Input(InputEvent::Key(key)) = event
            && key.pressed
            && key.key == Key::Escape
            && !self.input.is_composing()
        {
            return EventResponse {
                focus: FocusRequest::Clear,
                handled: true,
                ..Default::default()
            };
        }
        let activating = !self.active
            && context.phase == EventPhase::Target
            && matches!(
                event,
                WidgetEvent::Input(InputEvent::PointerButton {
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                })
            );
        // Locate the clicked visible character, map to source, then let the existing
        // source editor handle the pointer at that source caret. No private API used.
        if !self.active
            && context.phase == EventPhase::Target
            && matches!(
                event,
                WidgetEvent::Input(InputEvent::PointerButton {
                    button: PointerButton::Primary,
                    pressed: true,
                    ..
                })
            )
            && let (Some(point), Some(preview), Some(source)) =
                (context.local_position, &self.preview, &self.source_layout)
        {
            let px = self.spec.input.style.padding_x as f64;
            let py = self.spec.input.style.padding_y as f64;
            if let Ok(mut position) = preview
                .interactive
                .geometry
                .cursor_at(Point::new(point.x - px, point.y - py))
            {
                if let Some(object) = preview
                    .objects
                    .iter()
                    .find(|object| object.rect.contains(Point::new(point.x - px, point.y - py)))
                {
                    position.byte_index = object.object.byte_index;
                }
                position.byte_index = self
                    .projection
                    .source_offsets
                    .get(position.byte_index)
                    .copied()
                    .unwrap_or(0);
                if let Ok(caret) = source.geometry.caret(position, 1.0) {
                    context.local_position = Some(Point::new(
                        px + caret.origin.x - self.input.horizontal_scroll(),
                        py + caret.origin.y + caret.size.height * 0.5
                            - self.input.vertical_scroll(),
                    ));
                }
            }
        }
        let preedit_display = if let WidgetEvent::Input(InputEvent::ImePreedit { text, .. }) = event
        {
            self.input.selection().map(|selection| {
                let mut display = self.input.text().unwrap_or("").to_owned();
                display.replace_range(selection.range(), text);
                display
            })
        } else {
            None
        };
        let mut response = self.input.event_with_services(context, event, services);
        if !self.input.is_composing() {
            self.composition_text = None;
        } else if preedit_display.is_some()
            && !response.actions.iter().any(|a| {
                matches!(
                    a.payload::<zui::widgets::TextInputEvent>(),
                    Some(zui::widgets::TextInputEvent::Rejected(_))
                )
            })
        {
            self.composition_text = preedit_display;
        }
        if activating {
            // Reflow changes the physical position under the mouse. The activation
            // gesture places a caret only; don't extend it on release at old coordinates.
            self.input.event(context, &WidgetEvent::PointerCaptureLost);
            response.capture = CaptureRequest::Release;
        }
        if let WidgetEvent::FocusChanged(active) = event {
            self.active = *active;
            self.refresh_projection();
            response.invalidation = Invalidation::Layout;
        } else if !response.actions.is_empty() || response.invalidation == Invalidation::Layout {
            // Grow the source surface on edits; ordinary model acknowledgements
            // update the existing TextInput and preserve its undo/IME state.
            response.invalidation = Invalidation::Layout;
        }
        response
    }
}
impl Widget for MarkdownBlock {
    fn focusable(&self) -> bool {
        true
    }
    fn lifecycle(&mut self, id: zui::types::NodeId, event: Lifecycle) {
        self.input.lifecycle(id, event);
    }
    fn animate(&mut self, elapsed: Duration) -> AnimationUpdate {
        let mut update = self.input.animate(elapsed);
        let changed = self
            .projection
            .images
            .iter()
            .any(|(url, state)| self.spec.images.get(url) != *state);
        if changed {
            self.refresh_projection();
            update.invalidation = Invalidation::Layout;
        }
        if self
            .projection
            .images
            .iter()
            .any(|(_, state)| matches!(state, ImageState::Loading))
        {
            let poll = elapsed + Duration::from_millis(50);
            update.next_frame = Some(update.next_frame.map_or(poll, |old| old.min(poll)));
        }
        update
    }
    fn text_input(&self, context: PaintContext) -> Option<TextInputState> {
        if self.active {
            self.input.text_input(context)
        } else {
            None
        }
    }
    fn measure(&mut self, context: MeasureContext) -> Result<Size, LayoutError> {
        let width = context
            .input
            .known_width
            .unwrap_or(match context.input.available_width {
                AvailableSpace::Definite(w) => w,
                _ => 640.0,
            }) as f64;
        let content_width = self.content_width(width);
        self.resize_preview(width);
        let height = if self.active {
            let source = context
                .text
                .layout_interactive(TextRequest {
                    text: self
                        .composition_text
                        .as_deref()
                        .unwrap_or_else(|| self.input.text().unwrap_or("")),
                    style: &self.spec.input.text_style,
                    width: content_width,
                })
                .map_err(|e| LayoutError::Text(context.id, e))?;
            // Size follows actual source/preedit lines, never an arbitrary textarea height.
            source.layout.size.height
        } else {
            let preview = context
                .text
                .layout_rich(RichTextRequest {
                    text: &self.projection.rich,
                    style: &self.spec.input.text_style,
                    width: content_width,
                })
                .map_err(|e| LayoutError::Text(context.id, e))?;
            preview.interactive.layout.size.height
        };
        Ok(Size::new(
            width,
            (height + 2.0 * self.spec.input.style.padding_y as f64).max(40.0),
        ))
    }
    fn prepare(&mut self, context: PrepareContext) -> Result<(), LayoutError> {
        self.resize_preview(context.content_size.width);
        let width = self.content_width(context.content_size.width);
        if !self.active {
            self.preview = Some(
                context
                    .text
                    .layout_rich(RichTextRequest {
                        text: &self.projection.rich,
                        style: &self.spec.input.text_style,
                        width,
                    })
                    .map_err(|e| LayoutError::Text(context.id, e))?,
            );
            self.source_layout = Some(
                context
                    .text
                    .layout_interactive(TextRequest {
                        text: self.input.text().unwrap_or(""),
                        style: &self.spec.input.text_style,
                        width,
                    })
                    .map_err(|e| LayoutError::Text(context.id, e))?,
            );
        }
        self.input.prepare(context)
    }
    fn paint(&self, context: PaintContext, painter: &mut Painter<'_>) {
        if self.active {
            self.input.paint(context, painter);
        } else if let Some(preview) = &self.preview {
            painter.with_transform(
                Affine::translate(
                    context.content_bounds.origin.x + self.spec.input.style.padding_x as f64,
                    context.content_bounds.origin.y + self.spec.input.style.padding_y as f64,
                ),
                |p| {
                    // Paint code as a continuous full-width panel, including wrapped
                    // and blank lines. Inline code keeps its span background.
                    for range in &self.projection.code_blocks {
                        use zui::api::text::{TextAffinity, TextPosition};
                        if let Ok(rects) = preview.interactive.geometry.selection_rects(
                            TextPosition {
                                byte_index: range.start,
                                affinity: TextAffinity::Downstream,
                            },
                            TextPosition {
                                byte_index: range.end,
                                affinity: TextAffinity::Upstream,
                            },
                        ) && !rects.is_empty()
                        {
                            let top = rects
                                .iter()
                                .map(|r| r.origin.y)
                                .fold(f64::INFINITY, f64::min);
                            let bottom = rects
                                .iter()
                                .map(|r| r.origin.y + r.size.height)
                                .fold(f64::NEG_INFINITY, f64::max);
                            let padding = self.spec.input.style.padding_x as f64;
                            p.fill_rect(
                                Rect::new(
                                    -padding,
                                    top,
                                    context.content_bounds.size.width,
                                    bottom - top,
                                ),
                                self.spec.theme.markdown.code_background,
                            );
                        }
                    }
                    preview.paint(p, self.spec.input.style.foreground);
                },
            );
        }
    }
    fn event(&mut self, context: EventContext, event: &WidgetEvent) -> EventResponse {
        self.handle(
            context,
            event,
            &mut EventServices {
                clipboard: &mut UnavailableClipboard,
            },
        )
    }
    fn event_with_services(
        &mut self,
        context: EventContext,
        event: &WidgetEvent,
        services: &mut EventServices<'_>,
    ) -> EventResponse {
        self.handle(context, event, services)
    }
}

#[cfg(test)]
impl MarkdownBlock {
    pub(super) fn test_state(&self) -> (bool, String, usize, bool) {
        (
            self.active,
            self.input.text().unwrap().into(),
            self.input.selection().unwrap().focus,
            self.input.is_composing(),
        )
    }
    pub(super) fn test_preview_point(&self, needle: &str) -> Point {
        let position = zui::api::text::TextPosition {
            byte_index: self.projection.rich.text().find(needle).unwrap(),
            affinity: zui::api::text::TextAffinity::Downstream,
        };
        let caret = self
            .preview
            .as_ref()
            .unwrap()
            .interactive
            .geometry
            .caret(position, 1.0)
            .unwrap();
        Point::new(
            caret.origin.x + self.spec.input.style.padding_x as f64 + 0.1,
            caret.origin.y + caret.size.height * 0.5 + self.spec.input.style.padding_y as f64,
        )
    }
}

#[cfg(test)]
impl MarkdownBlock {
    pub(super) fn test_displayed_text(&self) -> &str {
        if self.active {
            self.input.text().unwrap()
        } else {
            self.projection.rich.text()
        }
    }
}
