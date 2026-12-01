import { describe, expect, it } from "vitest";
import { renderMarkdown, renderMarkdownBlocks } from "./markdownRendering";

describe("Markdown rendering", () => {
  it("formats writing snippets and keeps task controls disabled", () => {
    const source = [
      "[toc]", "# 风起", "**加粗** *斜体* ~~删除~~ ==高亮==", "> 引文",
      "- [x] 已完成\n- [ ] 待完成", "|章节|进度|\n|---|---|\n|序章|草稿|",
      "注释[^a]\n\n[^a]: 注释内容", "```text\n==不处理==\n```", "$a^2+b^2=c^2$",
    ].join("\n\n");
    const html = renderMarkdown(source, "reader");
    for (const expected of [
      '<h1 id="reader-heading-1">风起</h1>', '<a href="#reader-heading-1">风起</a>',
      "<strong>加粗</strong>", "<em>斜体</em>", "<s>删除</s>", "<mark>高亮</mark>",
      "<blockquote>", "<table>", "disabled", "checked", "<math", "注释内容", "==不处理==",
    ]) expect(html).toContain(expected);
  });

  it("keeps preview offline and treats document HTML as text", () => {
    const html = renderMarkdown(
      '<b>原始 HTML</b>\n\n[外部网址](https://example.org/) ![配图](https://example.org/image.png)',
      "reader",
    );
    expect(html).toContain("&lt;b&gt;");
    expect(html).toContain("〔图片：配图〕");
    expect(html).not.toMatch(/<img\b|href="https?:/i);
  });

  it("gives repeated headings and footnotes distinct targets in each pane", () => {
    const source = "[toc]\n\n# 同名\n\n# 同名\n\n引用[^a]\n\n[^a]: 正文";
    const first = renderMarkdown(source, "main");
    const second = renderMarkdown(source, "compare");
    expect(first).toContain('href="#main-heading-2"');
    expect(second).toContain('href="#compare-heading-2"');
    expect(first).toContain('href="#fn-main-1"');
    expect(second).toContain('href="#fn-compare-1"');
  });

  it("keeps [toc] literal inside code fences and handles multiple table-of-contents markers", () => {
    const html = renderMarkdown("[toc]\n\n# 标题\n\n```text\n[toc]\n```\n\n[toc]", "reader");
    expect(html.match(/<nav class="markdown-toc"/g)).toHaveLength(2);
    expect(html).toContain('[toc]\n</code>');
  });

  it("keeps independent source boundaries for live editing without including separator newlines", () => {
    const source = "# 风起\n\n> 引文\n> 下一句\n\n**强调**与脚注[^a]\n\n[^a]: 注释";
    const { blocks, footnotes } = renderMarkdownBlocks(source);
    expect(blocks.map(({ from, to }) => source.slice(from, to))).toEqual(["# 风起", "> 引文\n> 下一句", "**强调**与脚注[^a]"]);
    expect(blocks[0].html).toContain("<h1");
    expect(blocks[2].html).toContain("<strong>强调</strong>");
    expect(footnotes).toContain("注释");
  });
});
