declare module "markdown-it-task-lists" {
  import type MarkdownIt from "markdown-it";
  export default function taskLists(markdown: MarkdownIt, options?: { enabled?: boolean }): void;
}
declare module "markdown-it-footnote" {
  import type MarkdownIt from "markdown-it";
  export default function footnote(markdown: MarkdownIt): void;
}

declare module "markdown-it-mark" {
  import type MarkdownIt from "markdown-it";
  export default function mark(markdown: MarkdownIt): void;
}

