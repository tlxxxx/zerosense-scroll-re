import { history, undo } from "@codemirror/commands";
import { EditorSelection, EditorState } from "@codemirror/state";
import { describe, expect, it } from "vitest";
import { markdownSnippetTransaction, markdownSnippets, type MarkdownSnippet } from "./markdownSnippets";

function insert(doc: string, id: MarkdownSnippet, anchor = 0, head = anchor) {
  const state = EditorState.create({ doc, selection: { anchor, head } });
  return state.update(markdownSnippetTransaction(state, id)).state;
}

describe("Markdown quick reference", () => {
  it.each(markdownSnippets)("inserts the preview shown for $label", ({ id, preview }) => {
    expect(insert("", id).doc.toString()).toBe(preview);
  });

  it("selects the placeholder and wraps an existing selection without altering its surrounding text", () => {
    const sample = insert("甲乙", "bold", 1);
    expect(sample.doc.toString()).toBe("甲**粗体**乙");
    expect(sample.sliceDoc(sample.selection.main.from, sample.selection.main.to)).toBe("粗体");
    expect(insert("甲  中文  乙", "highlight", 1, 7).doc.toString()).toBe("甲  ==中文==  乙");
    expect(insert("甲\n\n乙", "italic", 0, 4).doc.toString()).toBe("*甲*\n\n*乙*");
  });

  it("puts block syntax between blank lines and keeps text when inserting a table or contents", () => {
    expect(insert("第一段\n第二段", "heading", 3).doc.toString()).toBe("第一段\n\n# 章节标题\n\n第二段");
    expect(insert("第一段\n\n第二段", "toc", 5, 8).doc.toString()).toBe("第一段\n\n[toc]\n\n第二段");
    expect(insert("保留这段", "table", 0, 4).doc.toString()).toBe("| 章节 | 进度 |\n| --- | --- |\n| 序章 | 草稿 |\n\n保留这段");
    expect(insert("引文一\n引文二", "quote", 0, 7).doc.toString()).toBe("> 引文一\n> 引文二");
    expect(insert("```\n源码\n```", "code", 0, 10).doc.toString()).toBe("````text\n```\n源码\n```\n````");
  });

  it("uses unique footnote labels, leaves the selected words intact, and appends the definition", () => {
    const next = insert("正文 后文\n\n[^A]: 前注", "footnote", 0, 2);
    expect(next.doc.toString()).toBe("正文[^a-2] 后文\n\n[^A]: 前注\n\n[^a-2]: 注释内容");
    expect(next.sliceDoc(next.selection.main.from, next.selection.main.to)).toBe("注释内容");
  });

  it("inserts at all cursors and gives each new footnote its own label", () => {
    const state = EditorState.create({
      doc: "甲和乙", selection: EditorSelection.create([EditorSelection.cursor(1), EditorSelection.cursor(3)], 1),
      extensions: EditorState.allowMultipleSelections.of(true),
    });
    const next = state.update(markdownSnippetTransaction(state, "footnote")).state;
    expect(next.doc.toString()).toBe("甲[^a]和乙[^a-2]\n\n[^a]: 注释内容\n\n[^a-2]: 注释内容");
    expect(next.selection.ranges.map((range) => next.sliceDoc(range.from, range.to))).toEqual(["注释内容", "注释内容"]);
  });

  it("undoes just the insertion, keeping nearby typing", () => {
    let state = EditorState.create({ extensions: [history()] });
    const dispatch = (transaction: ReturnType<EditorState["update"]>) => { state = transaction.state; };
    dispatch(state.update({ changes: { from: 0, insert: "甲" }, selection: { anchor: 1 }, userEvent: "input.type" }));
    dispatch(state.update(markdownSnippetTransaction(state, "math")));
    expect(undo({ state, dispatch })).toBe(true);
    expect(state.doc.toString()).toBe("甲");
  });
});
