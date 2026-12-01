import { useMemo } from "react";
import { followMarkdownAnchor, renderMarkdown } from "./markdownRendering";

export default function MarkdownReading({ source, docId }: { source: string; docId: string }) {
  const html = useMemo(() => renderMarkdown(source, docId), [source, docId]);
  if (!source.trim()) return <p className="reading-empty">本页暂无正文。</p>;
  return <article
    className="markdown-rendered markdown-reading"
    onClick={(event) => followMarkdownAnchor(event.nativeEvent, event.currentTarget)}
    dangerouslySetInnerHTML={{ __html: html }}
  />;
}

