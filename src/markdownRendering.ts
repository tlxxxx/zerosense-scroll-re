import MarkdownIt from "markdown-it";
import footnote from "markdown-it-footnote";
import mark from "markdown-it-mark";
import taskLists from "markdown-it-task-lists";
import { katex } from "@mdit/plugin-katex";

type Heading = { id: string; slug: string; label: string; level: number };
type MarkdownEnvironment = { docId: string; headings: Heading[] };
const markdown = new MarkdownIt({ html: false, linkify: false, breaks: true })
  .use(footnote)
  .use(mark)
  .use(taskLists, { enabled: false })
  .use(katex, { output: "mathml", trust: false, maxSize: 10, maxExpand: 500, strict: "ignore" });

const escape = markdown.utils.escapeHtml;
const slugOf = (text: string) => text.trim().toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, "").replace(/\s+/g, "-");

markdown.renderer.rules.image = (tokens, index) => {
  const alt = tokens[index].content;
  return `<span class="markdown-image-label">${alt ? `〔图片：${escape(alt)}〕` : "〔图片〕"}</span>`;
};
markdown.renderer.rules.link_open = (tokens, index, _options, env) => {
  const href = String(tokens[index].attrGet("href") ?? "");
  if (href.startsWith("#")) {
    let fragment = href.slice(1);
    try { fragment = decodeURIComponent(fragment); } catch { /* Keep the original fragment. */ }
    const heading = (env?.headings as Heading[] | undefined)?.find(({ slug }) => slug === fragment);
    if (heading) return `<a href="#${escape(heading.id)}">`;
  }
  return '<a class="markdown-link-label">';
};
markdown.renderer.rules.chapter_toc = (_tokens, _index, _options, env) => {
  const headings = env?.headings as Heading[] | undefined;
  if (!headings?.length) return '<p class="markdown-empty-toc">当前正文没有标题可列入目录。</p>';
  const minimum = headings.reduce((lowest, { level }) => Math.min(lowest, level), 6);
  return '<nav class="markdown-toc" aria-label="正文目录"><ul>' + headings.map(({ id, label, level }) =>
    `<li style="--heading-indent:${level - minimum}"><a href="#${escape(id)}">${escape(label)}</a></li>`).join("") + '</ul></nav>';
};

function parseMarkdown(source: string, docId: string) {
  const environment: MarkdownEnvironment = { docId, headings: [] };
  const tokens = markdown.parse(source, environment);
  const usedSlugs = new Set<string>();
  for (let index = 0; index < tokens.length && tokens[index].type !== "footnote_block_open"; index++) {
    const token = tokens[index];
    const inline = tokens[index + 1];
    if (token.type === "heading_open" && inline?.type === "inline") {
      const label = inline.children?.map((child) => child.content).join("").trim() || inline.content;
      const base = slugOf(label) || "标题";
      let slug = base;
      for (let suffix = 2; usedSlugs.has(slug); suffix++) slug = `${base}-${suffix}`;
      usedSlugs.add(slug);
      const id = `${docId}-heading-${environment.headings.length + 1}`;
      token.attrSet("id", id);
      environment.headings.push({ id, slug, label, level: Number(token.tag.slice(1)) });
    }
    if (token.type === "paragraph_open" && inline?.type === "inline" && /^\[toc\]$/i.test(inline.content.trim())) {
      token.type = "chapter_toc";
      token.nesting = 0;
      tokens.splice(index + 1, 2);
    }
  }

  return { tokens, render: (parts: typeof tokens) => markdown.renderer.render(parts, markdown.options, environment) };
}

export function renderMarkdown(source: string, docId: string) {
  const { tokens, render } = parseMarkdown(source, docId);
  return render(tokens);
}

export type MarkdownBlock = { from: number; to: number; html: string };

export function renderMarkdownBlocks(source: string) {
  const { tokens, render } = parseMarkdown(source, "live");
  const starts = [0];
  for (let index = 0; index < source.length; index++) {
    if (source[index] === "\n") starts.push(index + 1);
  }
  const footnotes = tokens.findIndex((token) => token.type === "footnote_block_open");
  const limit = footnotes === -1 ? tokens.length : footnotes;
  const blocks: MarkdownBlock[] = [];
  for (let index = 0; index < limit; index++) {
    const token = tokens[index];
    if (!token.map || token.level !== 0 || token.nesting < 0) continue;
    let end = index + 1;
    if (token.nesting === 1) {
      while (end < limit && !(tokens[end].level === 0 && tokens[end].nesting === -1)) end++;
      end = Math.min(end + 1, limit);
    }
    const from = starts[token.map[0]];
    const next = starts[token.map[1]];
    const to = next === undefined ? source.length : next - 1;
    if (from !== undefined && from < to) blocks.push({ from, to, html: render(tokens.slice(index, end)) });
    index = end - 1;
  }
  return { blocks, footnotes: footnotes === -1 ? "" : render(tokens.slice(footnotes)) };
}

export function followMarkdownAnchor(event: MouseEvent, pane: HTMLElement) {
  const anchor = event.target instanceof Element ? event.target.closest<HTMLAnchorElement>('a[href^="#"]') : null;
  const id = anchor?.getAttribute("href")?.slice(1);
  if (!id) return false;
  event.preventDefault();
  const target = pane.ownerDocument.getElementById(id);
  if (target && pane.contains(target)) target.scrollIntoView({ block: "start" });
  return true;
}
