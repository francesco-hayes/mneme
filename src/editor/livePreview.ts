// Live preview: Markdown that reads as formatted text while it is written.
//
// The text in the editor is still exactly the text on disk. Nothing here
// changes the document; it only changes how it is drawn. Away from the cursor
// the markers are hidden (`#`, `**`, `_`, backticks, `>`, link brackets and
// addresses), bullets are drawn as bullets, task boxes as checkboxes and
// `---` as a rule. On the lines the cursor or selection touches, every marker
// comes back, so what is typed is always what is seen.
//
// A read-only editor (enhanced notes) and an editor without focus show every
// line formatted.

import { syntaxTree } from "@codemirror/language";
import type { EditorState, Extension, Range } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";

/** A node of the Markdown syntax tree (`@lezer/common` is not a direct dependency). */
type SyntaxNode = ReturnType<ReturnType<typeof syntaxTree>["resolveInner"]>;

/** Classes the theme styles (theme.ts). */
export const livePreviewClass = {
  bullet: "cm-lp-bullet",
  checkbox: "cm-lp-checkbox",
  done: "cm-lp-done",
  quote: "cm-lp-quote",
  rule: "cm-lp-rule",
} as const;

const BULLETS = ["•", "◦", "▪"];

class BulletWidget extends WidgetType {
  readonly depth: number;
  constructor(depth: number) {
    super();
    this.depth = depth;
  }
  eq(other: BulletWidget) {
    return other.depth === this.depth;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = livePreviewClass.bullet;
    span.textContent = BULLETS[Math.min(this.depth, BULLETS.length - 1)];
    return span;
  }
}

class RuleWidget extends WidgetType {
  eq() {
    return true;
  }
  toDOM() {
    const span = document.createElement("span");
    span.className = livePreviewClass.rule;
    return span;
  }
}

class CheckboxWidget extends WidgetType {
  readonly checked: boolean;
  readonly readOnly: boolean;
  constructor(checked: boolean, readOnly: boolean) {
    super();
    this.checked = checked;
    this.readOnly = readOnly;
  }
  eq(other: CheckboxWidget) {
    return other.checked === this.checked && other.readOnly === this.readOnly;
  }
  toDOM(view: EditorView) {
    const box = document.createElement("input");
    box.type = "checkbox";
    box.className = livePreviewClass.checkbox;
    box.checked = this.checked;
    box.disabled = this.readOnly;
    box.tabIndex = -1;
    box.setAttribute("aria-label", this.checked ? "Done" : "Not done");
    // Toggled on mousedown, and the event kept from the editor, so the click
    // neither moves the cursor nor reveals the line's markers under it.
    box.addEventListener("mousedown", (event) => {
      event.preventDefault();
      if (!this.readOnly) toggleTask(view, view.posAtDOM(box));
    });
    return box;
  }
  ignoreEvent() {
    return true;
  }
}

/**
 * Ticks or unticks the task box that starts at `pos` (`[ ]` or `[x]`).
 * Returns false when there is no task box there.
 */
export function toggleTask(view: EditorView, pos: number): boolean {
  const marker = view.state.sliceDoc(pos, pos + 3);
  if (!/^\[[ xX]\]$/.test(marker)) return false;
  view.dispatch({
    changes: {
      from: pos + 1,
      to: pos + 2,
      insert: marker[1] === " " ? "x" : " ",
    },
    userEvent: "input",
  });
  return true;
}

/**
 * The numbers of the lines whose markers show: those the selection touches,
 * while the editor is editable and has focus. Empty otherwise.
 */
export function revealedLines(
  state: EditorState,
  focused: boolean,
): Set<number> {
  const lines = new Set<number>();
  if (!focused || state.readOnly) return lines;
  for (const range of state.selection.ranges) {
    const first = state.doc.lineAt(range.from).number;
    const last = state.doc.lineAt(range.to).number;
    for (let n = first; n <= last; n++) lines.add(n);
  }
  return lines;
}

function bulletDepth(node: SyntaxNode): number {
  let depth = 0;
  for (let p = node.parent; p; p = p.parent) {
    if (p.name === "BulletList" || p.name === "OrderedList") depth++;
  }
  return Math.max(0, depth - 1);
}

/**
 * The decorations for `state` between `from` and `to`, with the markers of
 * the lines in `revealed` left showing. A pure function of the state, so it
 * can be tested without a view.
 */
export function livePreviewDecorations(
  state: EditorState,
  revealed: Set<number>,
  ranges: readonly { from: number; to: number }[] = [
    { from: 0, to: state.doc.length },
  ],
): DecorationSet {
  const doc = state.doc;
  const readOnly = state.readOnly;
  // Collected first, then sorted: line decorations come out of the tree after
  // the ranges inside their lines.
  const found: { from: number; to: number; deco: Decoration }[] = [];
  const isRevealed = (pos: number) => revealed.has(doc.lineAt(pos).number);
  const hide = (from: number, to: number) => {
    // Hidden text never crosses a line break: CodeMirror would need a block
    // decoration for that, and a line made empty would still take room.
    if (to <= from || doc.lineAt(from).number !== doc.lineAt(to).number) return;
    if (isRevealed(from)) return;
    found.push({ from, to, deco: Decoration.replace({}) });
  };
  // A marker with the spaces that follow it (`# `, `> `).
  const hideWithSpace = (from: number, to: number) => {
    const line = doc.lineAt(to);
    let end = to;
    while (
      end < line.to &&
      (doc.sliceString(end, end + 1) === " " ||
        doc.sliceString(end, end + 1) === "\t")
    )
      end++;
    hide(from, end);
  };
  const quoteLines = new Set<number>();

  for (const { from, to } of ranges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter: (ref) => {
        const node = ref.node;
        switch (ref.name) {
          case "HeaderMark": {
            const parent = node.parent?.name ?? "";
            // Setext underlines (`===`) sit on a line of their own: left alone.
            if (!parent.startsWith("ATXHeading")) return;
            const line = doc.lineAt(ref.from);
            if (
              ref.from === line.from ||
              doc.sliceString(line.from, ref.from).trim() === ""
            ) {
              hideWithSpace(ref.from, ref.to);
            } else {
              // Closing hashes, `# Title ##`: hidden with the spaces before them.
              let start = ref.from;
              while (
                start > line.from &&
                doc.sliceString(start - 1, start) === " "
              )
                start--;
              hide(start, ref.to);
            }
            return;
          }
          case "EmphasisMark":
          case "StrikethroughMark":
            hide(ref.from, ref.to);
            return;
          case "CodeMark":
            // Backticks of inline code; a fenced block keeps its fences.
            if (node.parent?.name === "InlineCode") hide(ref.from, ref.to);
            return;
          case "Escape":
            hide(ref.from, ref.from + 1);
            return;
          case "Link": {
            // `[text](address "title")`: only the text stays. Reference
            // links (`[text][ref]`) and bare `[text]` are left as they are.
            const marks = node.getChildren("LinkMark");
            const url = node.getChild("URL");
            if (marks.length < 3 || url === null) return;
            hide(marks[0].from, marks[0].to);
            hide(marks[1].from, node.to);
            return;
          }
          case "Autolink":
            for (const mark of node.getChildren("LinkMark"))
              hide(mark.from, mark.to);
            return;
          case "Blockquote": {
            const first = doc.lineAt(ref.from).number;
            const last = doc.lineAt(ref.to).number;
            for (let n = first; n <= last; n++) quoteLines.add(n);
            return;
          }
          case "QuoteMark":
            hideWithSpace(ref.from, ref.to);
            return;
          case "ListMark": {
            if (node.parent?.parent?.name !== "BulletList") return;
            const isTask = node.parent.getChild("Task") !== null;
            if (isRevealed(ref.from)) return;
            if (isTask) {
              // The checkbox stands in for the bullet.
              hideWithSpace(ref.from, ref.to);
            } else {
              found.push({
                from: ref.from,
                to: ref.to,
                deco: Decoration.replace({
                  widget: new BulletWidget(bulletDepth(node.parent)),
                }),
              });
            }
            return;
          }
          case "TaskMarker": {
            // Always a checkbox, on the cursor's line too, so it can be ticked.
            const checked = doc.sliceString(ref.from + 1, ref.from + 2) !== " ";
            found.push({
              from: ref.from,
              to: ref.to,
              deco: Decoration.replace({
                widget: new CheckboxWidget(checked, readOnly),
              }),
            });
            const task = node.parent;
            if (checked && task !== null && ref.to < task.to) {
              found.push({
                from: ref.to,
                to: task.to,
                deco: Decoration.mark({ class: livePreviewClass.done }),
              });
            }
            return;
          }
          case "HorizontalRule":
            if (isRevealed(ref.from)) return;
            if (doc.lineAt(ref.from).number !== doc.lineAt(ref.to).number)
              return;
            found.push({
              from: ref.from,
              to: ref.to,
              deco: Decoration.replace({ widget: new RuleWidget() }),
            });
            return;
        }
      },
    });
  }

  for (const n of quoteLines) {
    const line = doc.line(n);
    found.push({
      from: line.from,
      to: line.from,
      deco: Decoration.line({ class: livePreviewClass.quote }),
    });
  }

  // Sorted by position, and a replaced range that would overlap one before
  // it is dropped (CodeMirror cannot hide the same text twice).
  found.sort((a, b) => a.from - b.from || a.to - b.to);
  const decorations: Range<Decoration>[] = [];
  let hiddenTo = -1;
  for (const { from, to, deco } of found) {
    const replaces = from < to && deco.spec.class === undefined;
    if (replaces) {
      if (from < hiddenTo) continue;
      hiddenTo = to;
    }
    decorations.push(deco.range(from, to));
  }
  return Decoration.set(decorations, true);
}

const livePreviewPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = this.build(view);
    }
    update(update: ViewUpdate) {
      if (
        update.docChanged ||
        update.viewportChanged ||
        update.selectionSet ||
        update.focusChanged ||
        syntaxTree(update.startState) !== syntaxTree(update.state)
      ) {
        this.decorations = this.build(update.view);
      }
    }
    build(view: EditorView) {
      return livePreviewDecorations(
        view.state,
        revealedLines(view.state, view.hasFocus),
        view.visibleRanges,
      );
    }
  },
  { decorations: (plugin) => plugin.decorations },
);

/** Live preview for the notes editor. */
export function livePreview(): Extension {
  return livePreviewPlugin;
}
