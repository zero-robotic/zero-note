//! Source is authoritative. Rendering never serializes Markdown back to source.
use super::images::ImageState;
use crate::theme::MarkdownColors;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use zui::api::text::{InlineObject, RichText, SpanStyle, StyleSpan};
use zui::types::Size;

pub struct Projection {
    pub rich: RichText,
    pub code_blocks: Vec<Range<usize>>,
    pub images: Vec<(String, ImageState)>,
    // One source boundary per displayed UTF-8 byte (queried at character boundaries).
    pub source_offsets: Vec<usize>,
}

pub fn blocks(source: &str) -> Vec<String> {
    let mut depth = 0usize;
    let mut starts = vec![0];
    for (event, range) in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH).into_offset_iter()
    {
        match event {
            Event::Start(_) => {
                if depth == 0 && range.start > *starts.last().unwrap() {
                    starts.push(range.start);
                }
                depth += 1;
            }
            Event::End(_) => depth = depth.saturating_sub(1),
            Event::Rule if depth == 0 && range.start > *starts.last().unwrap() => {
                starts.push(range.start)
            }
            _ => {}
        }
    }
    starts.push(source.len());
    let result: Vec<_> = starts
        .windows(2)
        .filter(|r| r[0] < r[1])
        .map(|r| source[r[0]..r[1]].to_owned())
        .collect();
    if result.is_empty() {
        vec![String::new()]
    } else {
        result
    }
}

pub fn project(source: &str, colors: &MarkdownColors) -> Projection {
    project_with_images(source, 640.0, colors, |_| None)
}

pub fn project_with_images(
    source: &str,
    width: f64,
    colors: &MarkdownColors,
    mut resolve: impl FnMut(&str) -> Option<ImageState>,
) -> Projection {
    let mut code_blocks = Vec::new();
    let mut code_start = None;
    let mut objects = Vec::new();
    let mut images = Vec::new();
    let mut pending_image: Option<(String, String, Range<usize>, usize)> = None;
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut offsets = vec![0];
    let mut styles = vec![SpanStyle::default()];
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut append = |value: &str, range: Range<usize>, style: &SpanStyle| {
        if value.is_empty() {
            return text.len();
        }
        let start = text.len();
        *offsets.last_mut().unwrap() = range.start;
        let exact = source.get(range.clone()) == Some(value);
        text.push_str(value);
        for i in 1..=value.len() {
            offsets.push(if exact {
                range.start + i
            } else if i == value.len() {
                range.end
            } else {
                range.start
            });
        }
        spans.push(StyleSpan {
            range: start..text.len(),
            style: style.clone(),
        });
        start
    };
    for (event, range) in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH).into_offset_iter()
    {
        // Alt text can contain emphasis and other inline events. Consume the
        // entire image as one display object while preserving its source range.
        if let Some((destination, alt, image_range, depth)) = &mut pending_image {
            match &event {
                Event::Start(_) => *depth += 1,
                Event::End(_) => *depth -= 1,
                Event::Text(value) | Event::Code(value) => alt.push_str(value),
                Event::SoftBreak | Event::HardBreak => alt.push(' '),
                _ => {}
            }
            if *depth == 0 {
                let state = resolve(destination);
                let style = styles.last().unwrap();
                match &state {
                    Some(ImageState::Ready(image)) => {
                        let extent = image.extent();
                        let scale = (width.max(1.0) / f64::from(extent.width)).min(1.0);
                        let size = Size::new(
                            f64::from(extent.width) * scale,
                            f64::from((f64::from(extent.height) * scale) as f32),
                        );
                        let byte_index = append("\u{fffc}", image_range.clone(), style);
                        objects.push(InlineObject {
                            byte_index,
                            image: image.clone(),
                            size,
                            baseline: size.height as f32,
                        });
                    }
                    _ => {
                        let label = if alt.is_empty() {
                            "图片"
                        } else {
                            alt.as_str()
                        };
                        let status = match &state {
                            Some(ImageState::Loading) => format!("[图片加载中：{label}]"),
                            Some(ImageState::Failed(error)) => {
                                format!("[图片加载失败：{label} · {error}]")
                            }
                            _ => format!("[图片] {label}"),
                        };
                        append(&status, image_range.clone(), style);
                    }
                }
                if let Some(state) = state {
                    images.push((destination.clone(), state));
                }
                pending_image = None;
            }
            continue;
        }
        if let Event::Start(Tag::Image { dest_url, .. }) = &event {
            pending_image = Some((dest_url.to_string(), String::new(), range, 1));
            continue;
        }
        match event {
            Event::Start(tag) => {
                let mut style = styles.last().unwrap().clone();
                match tag {
                    Tag::Heading { level, .. } => {
                        style.font_size = Some(match level as u8 {
                            1 => 30.0,
                            2 => 26.0,
                            3 => 22.0,
                            _ => 19.0,
                        });
                        style.weight = Some(700);
                    }
                    Tag::Strong => style.weight = Some(700),
                    Tag::Emphasis => style.italic = Some(true),
                    Tag::Strikethrough => style.strikethrough = Some(true),
                    Tag::Link { .. } => {
                        style.underline = Some(true);
                        style.foreground = Some(colors.link);
                    }
                    Tag::BlockQuote(_) => {
                        style.foreground = Some(colors.quote);
                        append("│ ", range.start..range.start, &style);
                    }
                    Tag::CodeBlock(_) => {
                        code_start = Some(append("", range.start..range.start, &style));
                    }
                    Tag::List(start) => lists.push(start),
                    Tag::Item => {
                        let marker = match lists.last_mut() {
                            Some(Some(number)) => {
                                let s = format!("{number}. ");
                                *number += 1;
                                s
                            }
                            _ => "• ".into(),
                        };
                        append(&marker, range.start..range.start, &style);
                    }
                    _ => {}
                }
                styles.push(style);
            }
            Event::End(tag) => {
                if tag == TagEnd::CodeBlock {
                    let end = append("", range.end..range.end, styles.last().unwrap());
                    if let Some(start) = code_start.take() {
                        code_blocks.push(start..end);
                    }
                }
                if matches!(
                    tag,
                    TagEnd::Paragraph
                        | TagEnd::Heading(_)
                        | TagEnd::Item
                        | TagEnd::CodeBlock
                        | TagEnd::BlockQuote(_)
                ) {
                    append("\n", range.end..range.end, styles.last().unwrap());
                }
                if matches!(tag, TagEnd::List(_)) {
                    lists.pop();
                }
                if styles.len() > 1 {
                    styles.pop();
                }
            }
            Event::Text(value) => {
                append(&value, range, styles.last().unwrap());
            }
            Event::Code(value) => {
                let mut style = styles.last().unwrap().clone();
                style.background = Some(colors.inline_code_background);
                style.foreground = Some(colors.inline_code_text);
                let content = source[range.clone()]
                    .find(value.as_ref())
                    .map(|n| range.start + n);
                let r = content.map_or(range, |n| n..n + value.len());
                append(&value, r, &style);
            }
            Event::SoftBreak | Event::HardBreak => {
                append("\n", range, styles.last().unwrap());
            }
            Event::Rule => {
                append("────────────────", range, styles.last().unwrap());
            }
            Event::Html(value) | Event::InlineHtml(value) => {
                append(&value, range, styles.last().unwrap());
            }
            _ => {}
        }
    }
    // Block separators belong to source, but should not add trailing visual rows.
    while text.ends_with('\n') {
        text.pop();
        offsets.pop();
    }
    for span in &mut spans {
        span.range.end = span.range.end.min(text.len());
    }
    spans.retain(|span| span.range.start < span.range.end);
    if text.is_empty() {
        return Projection {
            images,
            code_blocks,
            rich: RichText::plain("点击输入 Markdown…"),
            source_offsets: vec![0; "点击输入 Markdown…".len() + 1],
        };
    }
    for range in &mut code_blocks {
        range.end = range.end.min(text.len());
    }
    Projection {
        code_blocks,
        rich: RichText::new(text, spans)
            .expect("ordered parser spans")
            .with_objects(objects)
            .expect("ordered image markers"),
        images,
        source_offsets: offsets,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blocks_preserve_every_source_byte() {
        for source in [
            "",
            "\n# 标题\n\n段落 **加粗**\n\n- a\n- b\n",
            "```rust\n\nfn main() {}\n```\n\n尾部",
            "> 引用\n> 下一行\n\n---\n",
        ] {
            assert_eq!(blocks(source).concat(), source);
        }
    }
    #[test]
    fn nested_styles_and_unicode_click_mapping() {
        let source = "# 你好 **粗体和*斜体*** `code`";
        let p = project(source, &crate::theme::AppTheme::default().markdown);
        assert_eq!(p.rich.text(), "你好 粗体和斜体 code");
        assert!(
            p.rich
                .spans()
                .iter()
                .any(|s| s.style.weight == Some(700) && s.style.italic == Some(true))
        );
        let i = p.rich.text().find("斜").unwrap();
        assert_eq!(&source[p.source_offsets[i]..][..3], "斜");
        for (i, _) in p.rich.text().char_indices() {
            assert!(source.is_char_boundary(p.source_offsets[i]));
        }
    }
    #[test]
    fn entities_code_lists_and_unfinished_syntax_are_safe() {
        for source in [
            "&amp; **未结束",
            "- 一\n- 二\n",
            "```rs\nlet x = 1;\n```",
            "[链接](https://example.com)",
            "***",
        ] {
            let p = project(source, &crate::theme::AppTheme::default().markdown);
            assert_eq!(p.source_offsets.len(), p.rich.text().len() + 1);
            for (i, _) in p.rich.text().char_indices() {
                assert!(source.is_char_boundary(p.source_offsets[i]));
            }
        }
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;
    use zui::paint::{ImageLimits, ImageResource};
    use zui::types::Extent;

    #[test]
    fn inline_images_preserve_surrounding_styles_and_source_mapping() {
        let resource = ImageResource::from_rgba8(
            Extent::new(300, 100),
            vec![255; 300 * 100 * 4],
            ImageLimits::default(),
        )
        .unwrap();
        let source = "**前 ![描述 *强调*](one.png) 后** ![](two.png) `![代码](no.png)`";
        let p = project_with_images(
            source,
            101.0,
            &crate::theme::AppTheme::default().markdown,
            |_| Some(ImageState::Ready(resource.clone())),
        );
        assert_eq!(p.images.len(), 2);
        assert_eq!(p.rich.objects().len(), 2);
        assert_eq!(p.rich.text(), "前 \u{fffc} 后 \u{fffc} ![代码](no.png)");
        for object in p.rich.objects() {
            assert!(object.size.width <= 101.0);
            assert!((object.size.width / object.size.height - 3.0).abs() < 0.00001);
            assert!(source[p.source_offsets[object.byte_index]..].starts_with("!["));
        }
        let index = p.rich.text().find('后').unwrap();
        assert_eq!(p.source_offsets[index], source.find('后').unwrap());
        assert!(
            p.rich
                .spans()
                .iter()
                .any(|s| s.range.contains(&index) && s.style.weight == Some(700))
        );
        for (i, _) in p.rich.text().char_indices() {
            assert!(source.is_char_boundary(p.source_offsets[i]));
        }
        let failed = project_with_images(
            source,
            100.0,
            &crate::theme::AppTheme::default().markdown,
            |_| Some(ImageState::Failed("找不到文件".into())),
        );
        assert!(failed.rich.objects().is_empty());
        assert!(failed.rich.text().contains("描述 强调"));
        assert!(failed.rich.text().contains("图片加载失败"));
    }
}
