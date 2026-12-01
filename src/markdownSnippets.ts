import { isolateHistory } from "@codemirror/commands";
import { EditorSelection, type EditorState, type TransactionSpec } from "@codemirror/state";

const examples = {
  heading: { label: "标题", before: "# ", sample: "章节标题", after: "", mode: "lines" },
  bold: { label: "粗体", before: "**", sample: "粗体", after: "**", mode: "inline" },
  italic: { label: "斜体", before: "*", sample: "斜体", after: "*", mode: "inline" },
  strike: { label: "删除线", before: "~~", sample: "删除", after: "~~", mode: "inline" },
  highlight: { label: "高亮", before: "==", sample: "高亮", after: "==", mode: "inline" },
  quote: { label: "引用", before: "> ", sample: "一段引文", after: "", mode: "lines" },
  list: { label: "列表", before: "- ", sample: "一条记录", after: "\n- 另一条记录", mode: "lines" },
  task: { label: "任务列表", before: "- [x] 已完成\n- [ ] ", sample: "待完成", after: "", mode: "lines" },
  table: { label: "表格", before: "| 章节 | 进度 |\n| --- | --- |\n| ", sample: "序章", after: " | 草稿 |", mode: "prepend" },
  footnote: { label: "脚注", before: "注释示例[^a]\n\n[^a]: ", sample: "注释内容", after: "", mode: "footnote" },
  code: { label: "代码块", before: "```text\n", sample: "原样显示", after: "\n```", mode: "fence" },
  math: { label: "行内公式", before: "$", sample: "a^2+b^2=c^2", after: "$", mode: "inline" },
  toc: { label: "目录", before: "[toc]", sample: "", after: "", mode: "prepend" },
} as const;

export type MarkdownSnippet = keyof typeof examples;
export const markdownSnippets = (Object.keys(examples) as MarkdownSnippet[]).map((id) => {
  const { label, before, sample, after } = examples[id];
  return { id, label, preview: before + sample + after };
});

function blockGap(edge: string, side: "before" | "after" = "before") {
  if (!edge || edge === "\n\n") return "";
  const hasNewline = side === "before" ? edge.endsWith("\n") : edge.startsWith("\n");
  return hasNewline ? "\n" : "\n\n";
}

function footnoteInsertion(state: EditorState): TransactionSpec {
  const used = new Set(Array.from(state.doc.toString().matchAll(/\[\^([^\]\s]+)\]/g), (match) => match[1].toLowerCase()));
  const changes = state.selection.ranges.map((range) => {
    let label = "a";
    for (let suffix = 2; used.has(label); suffix++) label = `a-${suffix}`;
    used.add(label);
    const linePrefix = state.sliceDoc(state.doc.lineAt(range.to).from, range.to);
    const example = range.empty && !linePrefix.trim() ? "注释示例" : "";
    return { from: range.to, insert: `${example}[^${label}]`, label };
  });
  const end = state.doc.length;
  const gap = changes[changes.length - 1].from === end ? "\n\n" : blockGap(state.sliceDoc(Math.max(0, end - 2)));
  let cursor = end + gap.length + changes.reduce((length, change) => length + change.insert.length, 0);
  const sample = examples.footnote.sample;
  const selections: ReturnType<typeof EditorSelection.range>[] = [];
  const definitions = changes.map(({ label }) => {
    const prefix = `[^${label}]: `;
    const start = cursor + prefix.length;
    selections.push(EditorSelection.range(start, start + sample.length));
    cursor = start + sample.length + 2;
    return prefix + sample;
  });
  return {
    changes: [...changes, { from: end, insert: gap + definitions.join("\n\n") }],
    selection: EditorSelection.create(selections, state.selection.mainIndex),
  };
}

export function markdownSnippetTransaction(state: EditorState, id: MarkdownSnippet): TransactionSpec {
  const snippet = examples[id];
  const result = snippet.mode === "footnote" ? footnoteInsertion(state) : state.changeByRange((range) => {
    const selected = state.sliceDoc(range.from, range.to);
    let { before, sample, after }: { before: string; sample: string; after: string } = snippet;
    const to = snippet.mode === "prepend" ? range.from : range.to;

    if (selected && snippet.mode === "inline") {
      sample = selected.replace(/\S(?:.*?\S)?(?=[ \t]*$)/gm, (line) => before + line + after);
      if (sample === selected) sample = before + selected + after;
      before = "";
      after = "";
    } else if (selected && snippet.mode === "lines") {
      const prefix = id === "task" ? "- [ ] " : before;
      sample = selected.split("\n").map((line) => line ? prefix + line : line).join("\n");
      before = "";
      after = "";
    } else if (selected && snippet.mode === "fence") {
      let length = 3;
      for (const match of selected.matchAll(/`+/g)) length = Math.max(length, match[0].length + 1);
      const fence = "`".repeat(length);
      before = fence + "text\n";
      sample = selected;
      after = "\n" + fence;
    }

    const startGap = snippet.mode === "inline" ? "" : blockGap(state.sliceDoc(Math.max(0, range.from - 2), range.from));
    const endGap = snippet.mode === "inline" ? "" : blockGap(state.sliceDoc(to, to + 2), "after");
    const insert = startGap + before + sample + after + endGap;
    const start = range.from + startGap.length + before.length;
    const caret = selected && snippet.mode !== "prepend" ? range.from + insert.length - endGap.length : null;
    return {
      changes: { from: range.from, to, insert },
      range: caret === null ? EditorSelection.range(start, start + sample.length) : EditorSelection.cursor(caret),
    };
  });
  return { ...result, annotations: isolateHistory.of("full"), userEvent: "input.markdownSnippet", scrollIntoView: true };
}
