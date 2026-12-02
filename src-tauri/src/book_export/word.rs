use super::{add_file, reading_blocks, single_line, xml_escape, Archive, BlockKind, Chapter, XML};
use std::{fmt::Write, io::Cursor};
use zip::CompressionMethod::Deflated;

const WORD_NS: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPES: &str = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
<Override PartName="/docProps/core.xml" ContentType="application/vnd.openxmlformats-package.core-properties+xml"/>
</Types>"#;
const STYLES: &str = r#"
<w:docDefaults>
  <w:rPrDefault><w:rPr><w:sz w:val="24"/><w:szCs w:val="24"/><w:lang w:val="en-US" w:eastAsia="zh-CN"/></w:rPr></w:rPrDefault>
  <w:pPrDefault><w:pPr><w:spacing w:after="130" w:line="340" w:lineRule="auto"/></w:pPr></w:pPrDefault>
</w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
  <w:pPr><w:keepNext/><w:spacing w:after="400"/></w:pPr><w:rPr><w:b/><w:sz w:val="52"/><w:szCs w:val="52"/></w:rPr>
</w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
  <w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="240" w:after="210"/><w:outlineLvl w:val="0"/></w:pPr>
  <w:rPr><w:b/><w:sz w:val="36"/><w:szCs w:val="36"/></w:rPr>
</w:style>
<w:style w:type="paragraph" w:styleId="Heading2"><w:name w:val="heading 2"/><w:basedOn w:val="Normal"/><w:next w:val="Normal"/><w:qFormat/>
  <w:pPr><w:keepNext/><w:keepLines/><w:spacing w:before="190" w:after="120"/><w:outlineLvl w:val="1"/></w:pPr>
  <w:rPr><w:b/><w:sz w:val="28"/><w:szCs w:val="28"/></w:rPr>
</w:style>
<w:style w:type="paragraph" w:styleId="Code"><w:name w:val="Code"/><w:basedOn w:val="Normal"/>
  <w:pPr><w:ind w:left="300"/></w:pPr><w:rPr><w:rFonts w:ascii="Consolas" w:hAnsi="Consolas"/><w:sz w:val="21"/></w:rPr>
</w:style>"#;

pub(super) fn render(
    title: &str,
    chapters: &[Chapter<'_>],
    whole_book: bool,
) -> Result<Vec<u8>, String> {
    package(title, chapters, whole_book).map_err(|error| format!("无法生成 Word 文档（{error}）"))
}

fn package(
    title: &str,
    chapters: &[Chapter<'_>],
    whole_book: bool,
) -> zip::result::ZipResult<Vec<u8>> {
    let mut archive = Archive::new(Cursor::new(Vec::new()));
    add_file(
        &mut archive,
        "[Content_Types].xml",
        &format!("{XML}{TYPES}"),
        Deflated,
    )?;
    let rel_header = format!(
        r#"{XML}<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
    );
    let root_rels = format!(
        r#"{rel_header}<Relationship Id="rId1" Type="{REL_NS}/officeDocument" Target="word/document.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties" Target="docProps/core.xml"/></Relationships>"#
    );
    add_file(&mut archive, "_rels/.rels", &root_rels, Deflated)?;
    let word_rels = format!(
        r#"{rel_header}<Relationship Id="rId1" Type="{REL_NS}/styles" Target="styles.xml"/></Relationships>"#
    );
    add_file(
        &mut archive,
        "word/_rels/document.xml.rels",
        &word_rels,
        Deflated,
    )?;
    let metadata_title = xml_escape(&single_line(title));
    let metadata = format!(
        r#"{XML}<cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{metadata_title}</dc:title><dc:language>zh-CN</dc:language></cp:coreProperties>"#
    );
    add_file(&mut archive, "docProps/core.xml", &metadata, Deflated)?;
    let styles = format!(r#"{XML}<w:styles xmlns:w="{WORD_NS}">{STYLES}</w:styles>"#);
    add_file(&mut archive, "word/styles.xml", &styles, Deflated)?;

    let mut doc = format!(r#"{XML}<w:document xmlns:w="{WORD_NS}"><w:body>"#);
    if whole_book {
        paragraph(&mut doc, "Title", &single_line(title), false);
    }
    for (index, chapter) in chapters.iter().enumerate() {
        paragraph(&mut doc, "Heading1", &single_line(chapter.title), index > 0);
        for block in reading_blocks(chapter.body) {
            let style = match block.kind {
                BlockKind::Heading => "Heading2",
                BlockKind::Code => "Code",
                BlockKind::Text => "Normal",
            };
            paragraph(&mut doc, style, &block.text, false);
        }
    }
    doc.push_str(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1300" w:right="1420" w:bottom="1300" w:left="1420" w:header="600" w:footer="600" w:gutter="0"/></w:sectPr></w:body></w:document>"#);
    add_file(&mut archive, "word/document.xml", &doc, Deflated)?;
    Ok(archive.finish()?.into_inner())
}

fn paragraph(doc: &mut String, style: &str, text: &str, page_break: bool) {
    let _ = write!(doc, r#"<w:p><w:pPr><w:pStyle w:val="{style}"/>"#);
    if page_break {
        doc.push_str("<w:pageBreakBefore/>");
    }
    doc.push_str("</w:pPr><w:r>");
    for (line_index, line) in text.split('\n').enumerate() {
        if line_index > 0 {
            doc.push_str("<w:br/>");
        }
        for (part_index, part) in line.split('\t').enumerate() {
            if part_index > 0 {
                doc.push_str("<w:tab/>");
            }
            let _ = write!(
                doc,
                r#"<w:t xml:space="preserve">{}</w:t>"#,
                xml_escape(part)
            );
        }
    }
    doc.push_str("</w:r></w:p>");
}
