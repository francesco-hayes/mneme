import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { afterEach, expect, test } from "vitest";
import { notesExtensions } from "./extensions";
import {
  livePreviewDecorations,
  revealedLines,
  toggleTask,
} from "./livePreview";

function stateOf(text: string, cursor = 0, readOnly = false): EditorState {
  const state = EditorState.create({
    doc: text,
    selection: { anchor: cursor },
    extensions: [
      notesExtensions({ text, label: "Notes" }),
      EditorState.readOnly.of(readOnly),
    ],
  });
  ensureSyntaxTree(state, state.doc.length, 5000);
  return state;
}

/** The text as drawn: hidden ranges removed, widgets shown as `{…}`. */
function drawn(state: EditorState, revealed = new Set<number>()): string {
  const decorations = livePreviewDecorations(state, revealed);
  let out = "";
  let at = 0;
  const cursor = decorations.iter();
  for (; cursor.value !== null; cursor.next()) {
    const { from, to, value } = cursor;
    if (from === to && value.spec.widget === undefined) continue;
    if (value.spec.class !== undefined) continue;
    out += state.sliceDoc(at, from);
    const widget = value.spec.widget as
      { constructor: { name: string } } | undefined;
    if (widget) out += `{${widget.constructor.name.replace("Widget", "")}}`;
    at = to;
  }
  return out + state.sliceDoc(at);
}

test("hides heading, emphasis, code and link markers", () => {
  const state = stateOf(
    '# Title\nSome **bold**, _it_, ~~gone~~ and `code`.\nA [link](https://example.com "t") and <https://x.y>.',
  );
  expect(drawn(state)).toBe(
    "Title\nSome bold, it, gone and code.\nA link and https://x.y.",
  );
});

test("shows every marker on the lines the cursor is on", () => {
  const state = stateOf("# One\n## Two **b**");
  expect(drawn(state, new Set([2]))).toBe("One\n## Two **b**");
});

test("draws bullets, task boxes and rules, and keeps numbers", () => {
  const state = stateOf("- a\n  - b\n1. one\n- [ ] todo\n- [x] done\n\n---\n");
  expect(drawn(state)).toBe(
    "{Bullet} a\n  {Bullet} b\n1. one\n{Checkbox} todo\n{Checkbox} done\n\n{Rule}\n",
  );
});

test("keeps the task box on the cursor's line, with the bullet showing", () => {
  const state = stateOf("- [ ] todo");
  expect(drawn(state, new Set([1]))).toBe("- {Checkbox} todo");
});

test("hides quote markers and leaves fenced code alone", () => {
  const state = stateOf("> quoted\n> more\n\n```js\nlet a = `x`;\n```");
  expect(drawn(state)).toBe("quoted\nmore\n\n```js\nlet a = `x`;\n```");
});

test("reveals the selection's lines only while focused and editable", () => {
  const text = "a\nb\nc";
  const state = stateOf(text, 2);
  expect([...revealedLines(state, true)]).toEqual([2]);
  expect([...revealedLines(state, false)]).toEqual([]);
  expect([...revealedLines(stateOf(text, 2, true), true)]).toEqual([]);
});

let view: EditorView | null = null;
afterEach(() => {
  view?.destroy();
  view = null;
});

test("ticking a task box changes only the box", () => {
  view = new EditorView({ state: stateOf("- [ ] todo\n- [X] done") });
  expect(toggleTask(view, 2)).toBe(true);
  expect(view.state.sliceDoc()).toBe("- [x] todo\n- [X] done");
  expect(toggleTask(view, 13)).toBe(true);
  expect(view.state.sliceDoc()).toBe("- [x] todo\n- [ ] done");
  expect(toggleTask(view, 0)).toBe(false);
});
