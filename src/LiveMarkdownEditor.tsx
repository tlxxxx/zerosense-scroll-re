import { deleteCharBackward, deleteCharForward, redo, undo } from "@codemirror/commands";
import type { EditorState } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import type { ReactCodeMirrorRef } from "@uiw/react-codemirror";
import { forwardRef, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type RefObject } from "react";
import { followMarkdownAnchor, renderMarkdownBlocks } from "./markdownRendering";

type SourceRange = { from: number; to: number };
type EditingRange = SourceRange & { serial: number; anchor: number; head: number };
export type LiveMarkdownHandle = { run: (command: (view: EditorView) => void) => boolean };

function editingRange(state: EditorState): SourceRange {
  const { from, to } = state.selection.main;
  const { blocks } = renderMarkdownBlocks(state.doc.toString());
  const start = blocks.find((block) => block.from <= from && from <= block.to);
  const end = blocks.find((block) => block.from <= to && to <= block.to);
  return { from: start?.from ?? state.doc.lineAt(from).from, to: end?.to ?? state.doc.lineAt(to).to };
}

export default forwardRef<LiveMarkdownHandle, { source: string; editorRef: RefObject<ReactCodeMirrorRef>; typewriter: boolean }>(
  function LiveMarkdownEditor({ source: body, editorRef, typewriter }, ref) {
    const root = useRef<HTMLDivElement>(null);
    const input = useRef<HTMLTextAreaElement>(null);
    const nextSerial = useRef(0);
    const [active, setActive] = useState<EditingRange | null>(null);
    const composing = useRef(false);
    const source = useMemo(() => body.replace(/\r\n?/g, "\n"), [body]);
    const { blocks, footnotes } = useMemo(() => renderMarkdownBlocks(source), [source]);

    function activate(editor: EditorView, position?: number) {
      if (position !== undefined) editor.dispatch({ selection: { anchor: position } });
      const { anchor, head } = editor.state.selection.main;
      const range = editingRange(editor.state);
      setActive({ ...range, anchor, head, serial: ++nextSerial.current });
    }

    function syncSelection() {
      const editor = editorRef.current?.view;
      const field = input.current;
      if (editor && field && active) {
        if (field.value !== editor.state.sliceDoc(active.from, active.to)) return editor;
        const from = field.selectionStart + active.from;
        const to = field.selectionEnd + active.from;
        const anchor = field.selectionDirection === "backward" ? to : from;
        const head = anchor === from ? to : from;
        const selection = editor.state.selection.main;
        if (selection.anchor !== anchor || selection.head !== head) editor.dispatch({ selection: { anchor, head } });
      }
      return editor;
    }

    function run(command: (view: EditorView) => void) {
      const editor = syncSelection();
      if (!editor || composing.current) return false;
      command(editor);
      activate(editor);
      return true;
    }
    useImperativeHandle(ref, () => ({ run }));

    const serial = active?.serial;
    useLayoutEffect(() => {
      if (!input.current || !active) return;
      const start = Math.min(active.anchor, active.head) - active.from;
      const end = Math.max(active.anchor, active.head) - active.from;
      input.current.setSelectionRange(start, end, active.anchor > active.head ? "backward" : "forward");
      input.current.focus({ preventScroll: true });
      input.current.scrollIntoView({ block: typewriter ? "center" : "nearest" });
      // Only restore the caret when opening a different editing range.
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [serial]);

    useLayoutEffect(() => {
      const field = input.current;
      if (!field) return;
      field.style.height = "auto";
      field.style.height = `${field.scrollHeight}px`;
    }, [source, serial]);

    function update(field: HTMLTextAreaElement, inputType: string) {
      const editor = editorRef.current?.view;
      if (!active || !editor) return;
      const previous = editor.state.sliceDoc(active.from, active.to);
      const value = field.value;
      if (previous === value) return;
      let start = 0;
      let oldEnd = previous.length;
      let newEnd = value.length;
      while (start < oldEnd && start < newEnd && previous[start] === value[start]) start++;
      while (oldEnd > start && newEnd > start && previous[oldEnd - 1] === value[newEnd - 1]) {
        oldEnd--;
        newEnd--;
      }
      const insertion = value.slice(start, newEnd);
      const selection = { anchor: active.from + field.selectionStart, head: active.from + field.selectionEnd };
      editor.dispatch({
        changes: { from: active.from + start, to: active.from + oldEnd, insert: insertion },
        selection,
        userEvent: inputType === "insertFromPaste" ? "input.paste" : inputType.startsWith("delete") ? "delete" : "input.type",
      });
      const next = { ...active, ...selection, to: active.from + value.length };
      if (!composing.current && (insertion.includes("\n") || previous.slice(start, oldEnd).includes("\n"))) {
        const range = editingRange(editor.state);
        if (range.from !== next.from || range.to !== next.to) {
          setActive({ ...range, ...selection, serial: ++nextSerial.current });
          return;
        }
      }
      setActive(next);
    }

    function onEditorKey(event: KeyboardEvent<HTMLTextAreaElement>) {
      if (!active || event.nativeEvent.isComposing || composing.current || event.keyCode === 229) return;
      const field = event.currentTarget;
      const mod = event.ctrlKey || event.metaKey;
      const key = event.key.toLowerCase();
      if (key === "escape" && !mod && !event.altKey && !event.shiftKey) {
        field.blur();
        return;
      }
      if (mod && !event.altKey && (key === "z" || key === "y" || key === "a")) {
        event.preventDefault();
        if (key === "a") run((editor) => editor.dispatch({ selection: { anchor: 0, head: editor.state.doc.length } }));
        else run(key === "y" || event.shiftKey ? redo : undo);
        return;
      }
      if (mod || event.altKey || event.shiftKey || field.selectionStart !== field.selectionEnd) return;
      const caret = field.selectionStart;
      const backwards = key === "arrowleft" || key === "backspace";
      const forwards = key === "arrowright" || key === "delete";
      const atStart = backwards && caret === 0;
      const atEnd = forwards && caret === field.value.length;
      const above = key === "arrowup" && !field.value.slice(0, caret).includes("\n");
      const below = key === "arrowdown" && !field.value.slice(caret).includes("\n");
      if (!atStart && !atEnd && !above && !below) return;
      const editor = syncSelection();
      if (!editor) return;
      const position = active.from + caret;
      const line = editor.state.doc.lineAt(position);
      if ((atStart && position === 0) || (atEnd && position === editor.state.doc.length) ||
          (above && line.number === 1) || (below && line.number === editor.state.doc.lines)) return;
      event.preventDefault();
      if (key === "backspace" || key === "delete") {
        run(key === "backspace" ? deleteCharBackward : deleteCharForward);
      } else if (above || below) {
        const adjacent = editor.state.doc.line(line.number + (above ? -1 : 1));
        activate(editor, Math.min(adjacent.from + position - line.from, adjacent.to));
      } else {
        activate(editor, position + (atStart ? -1 : 1));
      }
    }

    function append() {
      run((editor) => {
        const end = editor.state.doc.length;
        const tail = editor.state.sliceDoc(Math.max(0, end - 2));
        const gap = !end || tail === "\n\n" ? "" : tail.endsWith("\n") ? "\n" : "\n\n";
        editor.dispatch({ changes: { from: end, insert: gap }, selection: { anchor: end + gap.length }, userEvent: "input" });
      });
    }

    const parts: { from: number; to: number; html?: string; editing?: boolean }[] = blocks.filter((block) =>
      !active || block.to <= active.from || block.from >= active.to);
    if (active) parts.push({ ...active, editing: true });
    parts.sort((a, b) => a.from - b.from);
    const content: typeof parts = [];
    let end = 0;
    for (const part of parts) {
      if (part.from > end && source.slice(end, part.from).trim()) content.push({ from: end, to: part.from });
      content.push(part);
      end = part.to;
    }
    if (end < source.length && source.slice(end).trim()) content.push({ from: end, to: source.length });

    return <div className="live-markdown-editor" ref={root} aria-label="即时渲染正文" onBlur={(event) => {
      if (!event.currentTarget.contains(event.relatedTarget)) {
        syncSelection();
        setActive(null);
      }
    }}>
      {content.map((part) => part.editing ? <textarea key={`edit-${active?.serial}`} ref={input} className="live-markdown-line"
        aria-label="编辑当前段落" value={source.slice(part.from, part.to)} rows={1} spellCheck={false}
        onChange={(event) => update(event.currentTarget, (event.nativeEvent as InputEvent).inputType ?? "")}
        onCompositionStart={() => { composing.current = true; }} onCompositionEnd={() => { composing.current = false; }}
        onKeyDown={onEditorKey} onSelect={syncSelection} /> : part.html ?
        <div key={`render-${part.from}`} className="markdown-rendered live-markdown-block" tabIndex={0}
          onClick={(event) => {
            if (root.current && followMarkdownAnchor(event.nativeEvent, root.current)) return;
            const editor = editorRef.current?.view;
            if (editor) activate(editor, part.to);
          }}
          onKeyDown={(event) => {
            if (event.target !== event.currentTarget || (event.key !== "Enter" && event.key !== " ")) return;
            event.preventDefault();
            const editor = editorRef.current?.view;
            if (editor) activate(editor, part.to);
          }}
          dangerouslySetInnerHTML={{ __html: part.html }} /> :
        <button key={`source-${part.from}`} type="button" className="live-markdown-more" onClick={() => {
          const editor = editorRef.current?.view;
          if (!editor) return;
          const start = part.from + (source.slice(part.from, part.to).match(/^\s*/)?.[0].length ?? 0);
          activate(editor, start);
        }}>编辑 Markdown 定义</button>)}
      {footnotes && <section className="markdown-rendered" onClick={(event) => { if (root.current) followMarkdownAnchor(event.nativeEvent, root.current); }} dangerouslySetInnerHTML={{ __html: footnotes }} />}
      {(!active || active.to < source.length) && <button type="button" className="live-markdown-more" onClick={append}>{source.trim() ? "继续写作" : "开始写作"}</button>}
    </div>;
  },
);
