use super::{reading_blocks, single_line, xml_chars, BlockKind, Chapter};
use krilla::{
    destination::XyzDestination,
    geom::Point,
    metadata::Metadata,
    outline::{Outline, OutlineNode},
    page::PageSettings,
    text::{Font, TextDirection},
    Document,
};
use unicode_linebreak::linebreaks;

const FONT: &[u8] = include_bytes!("../../assets/fonts/NotoSansSC-Regular.otf");
const WIDTH: f32 = 595.28;
const HEIGHT: f32 = 841.89;
const MARGIN: f32 = 62.0;

pub(super) fn render(
    title: &str,
    chapters: &[Chapter<'_>],
    whole_book: bool,
) -> Result<Vec<u8>, String> {
    let font = Font::new(FONT.into(), 0).ok_or("无法载入 PDF 中文字体")?;
    let metrics = ttf_parser::Face::parse(FONT, 0).map_err(|_| "无法读取 PDF 字体度量")?;
    let mut outline = Outline::new();
    let mut layout = Layout {
        document: Document::new(),
        font,
        metrics,
        page_index: 0,
        y: MARGIN,
        lines: Vec::new(),
    };
    layout.document.set_metadata(
        Metadata::new()
            .title(xml_chars(&single_line(title)).into_owned())
            .language("zh-CN".into()),
    );
    for (index, chapter) in chapters.iter().enumerate() {
        let chapter_title = xml_chars(&single_line(chapter.title)).into_owned();
        let destination = XyzDestination::new(layout.page_index, Point::from_xy(0.0, 0.0));
        outline.push_child(OutlineNode::new(chapter_title.clone(), destination));
        if whole_book && index == 0 {
            layout.paragraph(&single_line(title), 29.0, 26.0, MARGIN);
        }
        layout.paragraph(&chapter_title, 21.0, 15.0, MARGIN);
        for block in reading_blocks(chapter.body) {
            let (size, gap, inset) = match block.kind {
                BlockKind::Heading => (15.0, 9.0, 0.0),
                BlockKind::Text => (12.0, 7.0, 0.0),
                BlockKind::Code => (10.5, 8.0, 14.0),
            };
            layout.paragraph(&block.text, size, gap, MARGIN + inset);
        }
        layout.finish_page();
    }
    layout.document.set_outline(outline);
    layout
        .document
        .finish()
        .map_err(|error| format!("无法生成 PDF（{error:?}）"))
}

struct Line {
    text: String,
    size: f32,
    at: Point,
}

struct Layout<'a> {
    document: Document,
    font: Font,
    metrics: ttf_parser::Face<'a>,
    page_index: usize,
    y: f32,
    lines: Vec<Line>,
}

impl Layout<'_> {
    fn finish_page(&mut self) {
        let mut page = self
            .document
            .start_page_with(PageSettings::from_wh(WIDTH, HEIGHT).unwrap());
        let mut surface = page.surface();
        for line in self.lines.drain(..) {
            surface.draw_text(
                line.at,
                self.font.clone(),
                line.size,
                &line.text,
                false,
                TextDirection::Auto,
            );
        }
        let number = (self.page_index + 1).to_string();
        let x = (WIDTH - text_width(&self.metrics, &number, 9.0)) / 2.0;
        surface.draw_text(
            Point::from_xy(x, HEIGHT - 34.0),
            self.font.clone(),
            9.0,
            &number,
            false,
            TextDirection::Auto,
        );
        surface.finish();
        page.finish();
        self.page_index += 1;
        self.y = MARGIN;
    }

    fn paragraph(&mut self, text: &str, size: f32, gap: f32, left: f32) {
        let text = xml_chars(text).replace('\t', "    ");
        let leading = size * 1.65;
        for source_line in text.split('\n') {
            // Leave a small allowance for shaping differences from nominal glyph widths.
            for line in wrap(
                &self.metrics,
                source_line,
                size,
                WIDTH - left - MARGIN - 4.0,
            ) {
                if self.y + leading > HEIGHT - MARGIN {
                    self.finish_page();
                }
                if !line.is_empty() {
                    self.lines.push(Line {
                        text: line.to_owned(),
                        size,
                        at: Point::from_xy(left, self.y + size),
                    });
                }
                self.y += leading;
            }
        }
        self.y += gap;
    }
}

fn advance(font: &ttf_parser::Face<'_>, character: char, size: f32) -> f32 {
    let glyph = font
        .glyph_index(character)
        .unwrap_or(ttf_parser::GlyphId(0));
    f32::from(font.glyph_hor_advance(glyph).unwrap_or(font.units_per_em())) * size
        / f32::from(font.units_per_em())
}

fn text_width(font: &ttf_parser::Face<'_>, text: &str, size: f32) -> f32 {
    text.chars().map(|ch| advance(font, ch, size)).sum()
}

fn wrap<'a>(font: &ttf_parser::Face<'_>, text: &'a str, size: f32, limit: f32) -> Vec<&'a str> {
    let mut lines = Vec::new();
    let mut opportunities = linebreaks(text).peekable();
    let mut last_break = 0;
    let mut current = 0;
    let mut width = 0.0;
    for (index, ch) in text.char_indices() {
        if opportunities.peek().is_some_and(|&(at, _)| at == index) {
            last_break = index;
            opportunities.next();
        }
        let next_width = advance(font, ch, size);
        if width + next_width > limit && index > current {
            let end = if last_break > current {
                last_break
            } else {
                index
            };
            lines.push(text[current..end].trim_end());
            current = end;
            width = text_width(font, &text[current..index], size);
        }
        width += next_width;
    }
    lines.push(text[current..].trim_end());
    lines
}
