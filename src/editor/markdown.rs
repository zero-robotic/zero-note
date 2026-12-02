//! Source is authoritative. Rendering never serializes Markdown back to source.
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::ops::Range;
use zui_api::text::{RichText, SpanStyle, StyleSpan};
use zui_types::Color;

pub struct Projection {
    pub rich: RichText,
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

pub fn project(source: &str) -> Projection {
    let mut text = String::new();
    let mut spans = Vec::new();
    let mut offsets = vec![0];
    let mut styles = vec![SpanStyle::default()];
    let mut lists: Vec<Option<u64>> = Vec::new();
    let mut append = |value: &str, range: Range<usize>, style: &SpanStyle| {
        if value.is_empty() {
            return;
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
    };
    for (event, range) in Parser::new_ext(source, Options::ENABLE_STRIKETHROUGH).into_offset_iter()
    {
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
                        style.foreground = Some(Color::rgb(113, 177, 255));
                    }
                    Tag::BlockQuote(_) => {
                        style.foreground = Some(Color::rgb(160, 175, 196));
                        append("│ ", range.start..range.start, &style);
                    }
                    Tag::CodeBlock(_) => {
                        style.background = Some(Color::rgb(34, 43, 57));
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
                    Tag::Image { .. } => append("[图片] ", range.start..range.start, &style),
                    _ => {}
                }
                styles.push(style);
            }
            Event::End(tag) => {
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
            Event::Text(value) => append(&value, range, styles.last().unwrap()),
            Event::Code(value) => {
                let mut style = styles.last().unwrap().clone();
                style.background = Some(Color::rgb(45, 55, 72));
                style.foreground = Some(Color::rgb(227, 182, 126));
                let content = source[range.clone()]
                    .find(value.as_ref())
                    .map(|n| range.start + n);
                let r = content.map_or(range, |n| n..n + value.len());
                append(&value, r, &style);
            }
            Event::SoftBreak | Event::HardBreak => append("\n", range, styles.last().unwrap()),
            Event::Rule => append("────────────────", range, styles.last().unwrap()),
            Event::Html(value) | Event::InlineHtml(value) => {
                append(&value, range, styles.last().unwrap())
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
            rich: RichText::plain("点击输入 Markdown…"),
            source_offsets: vec![0; "点击输入 Markdown…".len() + 1],
        };
    }
    Projection {
        rich: RichText::new(text, spans).expect("ordered parser spans"),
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
        let p = project(source);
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
            let p = project(source);
            assert_eq!(p.source_offsets.len(), p.rich.text().len() + 1);
            for (i, _) in p.rich.text().char_indices() {
                assert!(source.is_char_boundary(p.source_offsets[i]));
            }
        }
    }
}
