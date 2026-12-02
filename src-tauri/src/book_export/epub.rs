use super::{add_file, parser, xml_chars, xml_escape, Archive, Chapter, XML};
use pulldown_cmark::{Event, Tag, TagEnd};
use std::{collections::HashMap, fmt::Write, io::Cursor};
use zip::CompressionMethod;

const CONTAINER: &str = r#"<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="EPUB/book.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#;
const CSS: &str = "body{line-height:1.75;overflow-wrap:break-word}h1{line-height:1.35}pre{white-space:pre-wrap}table{border-collapse:collapse}td,th{border:1px solid;padding:.25em .5em}";

pub(super) fn render(title: &str, chapters: &[Chapter<'_>]) -> Result<Vec<u8>, String> {
    package(title, chapters).map_err(|error| format!("无法生成 EPUB（{error}）"))
}

fn package(title: &str, chapters: &[Chapter<'_>]) -> zip::result::ZipResult<Vec<u8>> {
    let mut archive = Archive::new(Cursor::new(Vec::new()));
    let deflated = CompressionMethod::Deflated;
    // The mimetype entry must be first and uncompressed for EPUB recognition.
    add_file(
        &mut archive,
        "mimetype",
        "application/epub+zip",
        CompressionMethod::Stored,
    )?;
    add_file(
        &mut archive,
        "META-INF/container.xml",
        &format!("{XML}{CONTAINER}"),
        deflated,
    )?;
    add_file(&mut archive, "EPUB/book.css", CSS, deflated)?;

    let uuid = crate::uuid();
    let identifier = format!("urn:uuid:{uuid}");
    let date = time::OffsetDateTime::now_utc();
    let modified = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        date.year(),
        u8::from(date.month()),
        date.day(),
        date.hour(),
        date.minute(),
        date.second()
    );
    let title = xml_escape(&super::single_line(title));
    let mut manifest = String::new();
    let mut spine = String::new();
    let mut toc = String::new();
    let mut ncx = String::new();

    for (index, chapter) in chapters.iter().enumerate() {
        let number = index + 1;
        let id = format!("chapter-{number}");
        let filename = format!("{id}.xhtml");
        let caption = xml_escape(&super::single_line(chapter.title));
        let body = chapter_html(chapter.body);
        let content = xhtml(
            &caption,
            &format!(
                r#"<section epub:type="chapter" id="{id}"><h1>{caption}</h1>{body}</section>"#
            ),
        );
        add_file(
            &mut archive,
            &format!("EPUB/{filename}"),
            &content,
            deflated,
        )?;
        let _ = write!(
            manifest,
            r#"<item id="{id}" href="{filename}" media-type="application/xhtml+xml"/>"#
        );
        let _ = write!(spine, r#"<itemref idref="{id}"/>"#);
        let _ = write!(toc, r##"<li><a href="{filename}#{id}">{caption}</a></li>"##);
        let _ = write!(
            ncx,
            r##"<navPoint id="{id}" playOrder="{number}"><navLabel><text>{caption}</text></navLabel><content src="{filename}#{id}"/></navPoint>"##
        );
    }

    let nav = xhtml(
        "目录",
        &format!(r#"<nav epub:type="toc" id="toc"><h1>目录</h1><ol>{toc}</ol></nav>"#),
    );
    add_file(&mut archive, "EPUB/nav.xhtml", &nav, deflated)?;
    let ncx = format!(
        r#"{XML}<ncx xmlns="http://www.daisy.org/z3986/2005/ncx/" version="2005-1"><head><meta name="dtb:uid" content="{identifier}"/><meta name="dtb:depth" content="1"/><meta name="dtb:totalPageCount" content="0"/><meta name="dtb:maxPageNumber" content="0"/></head><docTitle><text>{title}</text></docTitle><navMap>{ncx}</navMap></ncx>"#
    );
    add_file(&mut archive, "EPUB/toc.ncx", &ncx, deflated)?;
    let opf = format!(
        r#"{XML}<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:identifier id="book-id">{identifier}</dc:identifier><dc:title>{title}</dc:title><dc:language>zh-CN</dc:language><meta property="dcterms:modified">{modified}</meta></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/><item id="css" href="book.css" media-type="text/css"/>{manifest}</manifest><spine toc="ncx">{spine}</spine></package>"#
    );
    add_file(&mut archive, "EPUB/book.opf", &opf, deflated)?;
    Ok(archive.finish()?.into_inner())
}

fn xhtml(title: &str, body: &str) -> String {
    format!(
        r#"{XML}<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops" xml:lang="zh-CN" lang="zh-CN"><head><title>{title}</title><link rel="stylesheet" type="text/css" href="book.css"/></head><body>{body}</body></html>"#
    )
}

fn chapter_html(markdown: &str) -> String {
    let mut footnotes = HashMap::new();
    let mut footnote_id = |label| {
        let next = footnotes.len() + 1;
        format!("note-{}", footnotes.entry(label).or_insert(next)).into()
    };
    let events = parser(markdown).filter_map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
        Event::Start(Tag::Image { .. } | Tag::Link { .. })
        | Event::End(TagEnd::Image | TagEnd::Link) => None,
        Event::SoftBreak => Some(Event::HardBreak),
        Event::TaskListMarker(checked) => {
            Some(Event::Text(if checked { "☑ " } else { "☐ " }.into()))
        }
        Event::Start(Tag::FootnoteDefinition(label)) => {
            Some(Event::Start(Tag::FootnoteDefinition(footnote_id(label))))
        }
        Event::FootnoteReference(label) => Some(Event::FootnoteReference(footnote_id(label))),
        other => Some(other),
    });
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, events);
    xml_chars(&html).into_owned()
}
