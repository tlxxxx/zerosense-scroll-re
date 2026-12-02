mod epub;
mod pdf;
mod word;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use std::{
    borrow::Cow,
    io::{Cursor, Write},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

pub(super) struct Chapter<'a> {
    pub title: &'a str,
    pub body: &'a str,
}

pub(super) fn render(
    format: &str,
    title: &str,
    chapters: &[Chapter<'_>],
    whole_book: bool,
) -> Result<Vec<u8>, String> {
    match format {
        "txt" => Ok(plain_book(title, chapters).into_bytes()),
        "md" => Ok(markdown_book(title, chapters).into_bytes()),
        "epub" => epub::render(title, chapters),
        "pdf" => pdf::render(title, chapters, whole_book),
        "docx" => word::render(title, chapters, whole_book),
        _ => Err("导出格式无效".into()),
    }
}

pub(super) fn mime(format: &str) -> Result<&'static str, String> {
    match format {
        "txt" => Ok("text/plain"),
        "md" => Ok("text/markdown"),
        "html" => Ok("text/html"),
        "epub" => Ok("application/epub+zip"),
        "pdf" => Ok("application/pdf"),
        "docx" => Ok("application/vnd.openxmlformats-officedocument.wordprocessingml.document"),
        _ => Err("导出格式无效".into()),
    }
}

pub(super) fn filename(title: &str, format: &str) -> String {
    let mut sanitized = String::new();
    for ch in title.chars() {
        let ch = if ch.is_control() || r#"<>:"/\|?*"#.contains(ch) {
            '_'
        } else {
            ch
        };
        // Leave room for the extension within Android's 255-byte filename limit.
        if sanitized.len() + ch.len_utf8() > 240 {
            break;
        }
        sanitized.push(ch);
    }
    let stem = sanitized.trim_matches(|ch: char| ch == '.' || ch.is_whitespace());
    let device = stem
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            device.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(
                    suffix,
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                )
            })
        });
    match stem {
        "" => format!("零感卷轴导出.{format}"),
        _ if reserved => format!("_{stem}.{format}"),
        _ => format!("{stem}.{format}"),
    }
}

fn single_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain_book(title: &str, chapters: &[Chapter<'_>]) -> String {
    let mut text = format!("{}\n", single_line(title));
    for (index, chapter) in chapters.iter().enumerate() {
        let title = single_line(chapter.title);
        let numbered = title
            .strip_prefix('第')
            .and_then(|rest| rest.split_once('章'))
            .filter(|(number, _)| {
                !number.is_empty()
                    && number.chars().all(|ch| {
                        ch.is_ascii_digit()
                            || "０１２３４５６７８９〇零一二三四五六七八九十百千万两".contains(ch)
                    })
            });
        text.push('\n');
        if let Some((number, caption)) = numbered {
            text.push_str(&format!("第{number}章"));
            if !caption.trim_start().is_empty() {
                text.push(' ');
                text.push_str(caption.trim_start());
            }
        } else {
            text.push_str(&format!("第{}章 ", index + 1));
            text.push_str(&title);
        }
        text.push('\n');
        for block in reading_blocks(chapter.body) {
            text.push('\n');
            text.push_str(&block.text);
            text.push('\n');
        }
    }
    text
}

fn escape_heading(text: &str) -> String {
    let mut escaped = String::new();
    for ch in single_line(text).chars() {
        if r#"\*_[]<>&#~$^="#.contains(ch) || ch == char::from(96) {
            escaped.push('\\');
        }
        escaped.push(ch);
    }
    escaped
}

fn markdown_book(title: &str, chapters: &[Chapter<'_>]) -> String {
    let mut markdown = format!("# {}\n", escape_heading(title));
    for chapter in chapters {
        markdown.push_str(&format!("\n## {}\n\n", escape_heading(chapter.title)));
        append_markdown_body(&mut markdown, chapter.body);
        markdown.push('\n');
    }
    markdown
}

fn append_markdown_body(markdown: &mut String, body: &str) {
    let mut previous = 0;
    let mut depth = 0;
    for (event, range) in parser(body).into_offset_iter() {
        match event {
            Event::Start(tag) => {
                if depth == 0 {
                    let source = &body[range.clone()];
                    match tag {
                        Tag::Heading { level, .. } => {
                            markdown.push_str(&body[previous..range.start]);
                            let marks = "#".repeat((level as usize + 2).min(6));
                            let heading = source.trim_end_matches(['\r', '\n']);
                            if let Some((label, _)) = heading.rsplit_once('\n') {
                                markdown.push_str(&format!("{marks} {}", single_line(label)));
                            } else {
                                markdown.push_str(&marks);
                                markdown.push_str(heading.trim_start().trim_start_matches('#'));
                            }
                            markdown.push('\n');
                            previous = range.end;
                        }
                        Tag::CodeBlock(CodeBlockKind::Fenced(_)) => {
                            let mut lines = source.lines();
                            let opening = lines.next().unwrap_or_default().trim_start();
                            let marker = opening.chars().next().unwrap_or_default();
                            let count = opening.chars().take_while(|&ch| ch == marker).count();
                            let closed = lines.last().is_some_and(|line| {
                                let contents = line.trim_start_matches(' ');
                                let padding = line.len() - contents.len();
                                let contents = contents.trim_end();
                                padding < 4
                                    && contents.len() >= count
                                    && contents.chars().all(|ch| ch == marker)
                            });
                            if !closed {
                                markdown.push_str(&body[previous..range.end]);
                                markdown.push('\n');
                                markdown.extend(std::iter::repeat_n(marker, count));
                                markdown.push('\n');
                                previous = range.end;
                            }
                        }
                        Tag::HtmlBlock => {
                            // Render raw HTML as text, including blocks that would absorb the next chapter.
                            markdown.push_str(&body[previous..range.start]);
                            let longest_run = source
                                .split(|ch| ch != '~')
                                .map(str::len)
                                .max()
                                .unwrap_or(0);
                            let fence = "~".repeat((longest_run + 1).max(3));
                            markdown.push_str(&format!(
                                "{fence}html\n{}\n{fence}\n",
                                source.trim_end_matches(['\r', '\n'])
                            ));
                            previous = range.end;
                        }
                        _ => {}
                    }
                }
                depth += 1;
            }
            Event::End(_) => depth -= 1,
            _ => {}
        }
    }
    markdown.push_str(&body[previous..]);
    if !markdown.ends_with('\n') {
        markdown.push('\n');
    }
}

fn parser(text: &str) -> Parser<'_> {
    Parser::new_ext(
        text,
        Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_MATH,
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockKind {
    Text,
    Heading,
    Code,
}

struct Block {
    kind: BlockKind,
    text: String,
}

fn push_block(blocks: &mut Vec<Block>, kind: BlockKind, text: &mut String) {
    let content = text.trim_end();
    if !content.trim_start().is_empty() {
        blocks.push(Block {
            kind,
            text: content.to_owned(),
        });
    }
    text.clear();
}

fn reading_blocks(markdown: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut text = String::new();
    let mut lists = Vec::<Option<u64>>::new();
    let mut table_column = 0;
    for event in parser(markdown) {
        match event {
            Event::Text(value)
            | Event::Code(value)
            | Event::InlineMath(value)
            | Event::DisplayMath(value)
            | Event::Html(value)
            | Event::InlineHtml(value) => {
                text.push_str(&value);
            }
            Event::SoftBreak | Event::HardBreak => text.push('\n'),
            Event::TaskListMarker(checked) => text.push_str(if checked { "[x] " } else { "[ ] " }),
            Event::FootnoteReference(label) => text.push_str(&format!("[{label}]")),
            Event::Start(Tag::FootnoteDefinition(label)) => text.push_str(&format!("[{label}] ")),
            Event::Start(Tag::List(start)) => {
                push_block(&mut blocks, BlockKind::Text, &mut text);
                lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
            }
            Event::Start(Tag::Item) => {
                text.push_str(&"　".repeat(lists.len().saturating_sub(1)));
                if let Some(Some(number)) = lists.last_mut() {
                    text.push_str(&format!("{number}. "));
                    *number = number.saturating_add(1);
                } else {
                    text.push_str("• ");
                }
            }
            Event::Start(Tag::TableCell) => {
                if table_column > 0 {
                    text.push_str("  |  ");
                }
                table_column += 1;
            }
            Event::End(TagEnd::TableHead | TagEnd::TableRow) => {
                push_block(&mut blocks, BlockKind::Text, &mut text);
                table_column = 0;
            }
            Event::End(TagEnd::Heading(_)) => {
                push_block(&mut blocks, BlockKind::Heading, &mut text)
            }
            Event::End(TagEnd::CodeBlock) => push_block(&mut blocks, BlockKind::Code, &mut text),
            Event::End(
                TagEnd::Paragraph | TagEnd::Item | TagEnd::FootnoteDefinition | TagEnd::HtmlBlock,
            ) => {
                push_block(&mut blocks, BlockKind::Text, &mut text);
            }
            Event::Rule => {
                push_block(&mut blocks, BlockKind::Text, &mut text);
                blocks.push(Block {
                    kind: BlockKind::Text,
                    text: "⁂".into(),
                });
            }
            _ => {}
        }
    }
    push_block(&mut blocks, BlockKind::Text, &mut text);
    blocks
}

fn xml_chars(text: &str) -> Cow<'_, str> {
    let valid = |ch| matches!(ch, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..='\u{10ffff}');
    if text.chars().all(valid) {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(
            text.chars()
                .map(|ch| if valid(ch) { ch } else { '\u{fffd}' })
                .collect(),
        )
    }
}

fn xml_escape(text: &str) -> String {
    xml_chars(text)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>"#;
type Archive = ZipWriter<Cursor<Vec<u8>>>;

fn add_file(
    archive: &mut Archive,
    path: &str,
    contents: &str,
    compression: CompressionMethod,
) -> zip::result::ZipResult<()> {
    let options = SimpleFileOptions::default().compression_method(compression);
    archive.start_file(path, options)?;
    archive.write_all(contents.as_bytes())?;
    Ok(())
}
