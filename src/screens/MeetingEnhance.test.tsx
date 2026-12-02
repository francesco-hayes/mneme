// Enhanced notes in the meeting view and on Home (issue 043): the Enhance
// button's states, the My notes / Enhanced switch, streaming and Cancel, the
// replace and host questions, errors, and the Home mark.

import { fireEvent, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { NotesSource } from "../lib/api";
import {
  MOCK_CANCELLED_BY_MEETING,
  MOCK_LAN_SERVER,
  mockApi,
  type MockOptions,
} from "../lib/api/mock";
import { seedMeetingsEnhanced } from "../lib/api/mockSeed";
import { notesText, queryNotesEditor, typeInNotes } from "../test/editor";
import { advance, renderShell } from "../test/render";

const LOCAL_SERVER: NotesSource = {
  kind: "server",
  baseUrl: "http://localhost:1234/v1",
  model: "qwen3.5-4b",
  contextTokens: 32_768,
  hasApiKey: false,
};
/** 4 steps of 250 ms, the clock ticking each second: a one-second run. */
const STEP = 250;
const RUN = 4 * STEP;
const ENHANCED = "Enhanced notes";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

function reset(options: MockOptions = {}) {
  mockApi.mock.reset({
    enhance: { steps: 4, stepMs: STEP },
    stopDelayMs: 0,
    settings: { notesSource: LOCAL_SERVER },
    ...options,
  });
}

async function openMeeting(meetingId = "mtg-standup") {
  renderShell({ route: { name: "meeting", meetingId } });
  await advance();
}

const topBar = () => within(screen.getByRole("banner"));
const enhanceButton = () =>
  topBar().getByRole("button", { name: /Enhance notes|Re-enhance|Enhancing…/ });
const tab = (name: string) => screen.queryByRole("tab", { name });
async function press(button: HTMLElement) {
  fireEvent.click(button);
  await advance();
}
const dialog = () => screen.queryByRole("alertdialog");

describe("the Enhance button", () => {
  test("reads Enhance notes on a meeting without enhanced notes, with no switch", async () => {
    reset();
    await openMeeting();
    expect(enhanceButton()).toHaveTextContent("Enhance notes");
    expect(enhanceButton()).toBeEnabled();
    expect(tab("Enhanced")).toBeNull();
  });

  test("reads Re-enhance once there are enhanced notes", async () => {
    reset({ meetings: seedMeetingsEnhanced });
    await openMeeting("mtg-standup");
    expect(enhanceButton()).toHaveTextContent("Re-enhance");
    expect(enhanceButton()).toBeEnabled();
    expect(topBar().queryByText("Out of date")).toBeNull();
  });

  test("says Out of date beside Re-enhance when the notes changed since", async () => {
    reset({ meetings: seedMeetingsEnhanced });
    await openMeeting("mtg-planning");
    expect(enhanceButton()).toHaveTextContent("Re-enhance");
    expect(enhanceButton()).toBeEnabled();
    expect(topBar().getByText("Out of date")).toBeInTheDocument();
  });

  test("is off with the reason while a meeting is being recorded", async () => {
    reset();
    await mockApi.startMeeting();
    await openMeeting("mtg-standup");
    expect(enhanceButton()).toBeDisabled();
    expect(topBar().getByText("Not while recording")).toBeInTheDocument();
    expect(enhanceButton()).toHaveAttribute(
      "title",
      expect.stringContaining("while a meeting is being recorded"),
    );
  });

  test("is off with the reason while another meeting is being enhanced", async () => {
    reset({ enhance: { steps: 20, stepMs: STEP } });
    await mockApi.enhanceMeeting("mtg-planning");
    await openMeeting("mtg-standup");
    // A window that opens mid-run learns of it from the next tick.
    await advance(1000);
    expect(enhanceButton()).toBeDisabled();
    expect(topBar().getByText("Enhancing another meeting")).toBeInTheDocument();
  });

  test("with no source set up, it explains and opens Settings at Notes model", async () => {
    reset({ settings: {} });
    await openMeeting();
    await press(enhanceButton());
    const question = dialog();
    expect(question).toHaveAccessibleName("Enhance notes needs a notes model");
    await press(
      within(question!).getByRole("button", { name: "Open Settings" }),
    );

    expect(
      screen.getByRole("heading", { name: "Settings" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("radiogroup", { name: /notes model runs/ }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "Enhance notes needs a notes model. Choose where it runs.",
      ),
    ).toBeInTheDocument();
  });
});

describe("a run in the meeting view", () => {
  test("streams into Enhanced with progress and Cancel, then is editable and saved", async () => {
    reset();
    const save = vi.spyOn(mockApi, "saveEnhancedNotes");
    await openMeeting();
    await press(enhanceButton());

    // The switch appears on Enhanced, with the run's progress.
    expect(tab("Enhanced")).toHaveAttribute("aria-selected", "true");
    expect(enhanceButton()).toHaveTextContent("Enhancing…");
    expect(enhanceButton()).toBeDisabled();
    expect(screen.getByText(/^Enhancing… 0:00/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Cancel" })).toBeEnabled();

    await advance(2 * STEP);
    const partial = notesText(ENHANCED);
    expect(partial.length).toBeGreaterThan(0);
    expect(partial.startsWith("# Standup")).toBe(true);

    await advance(2 * STEP);
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    expect(enhanceButton()).toHaveTextContent("Re-enhance");
    expect(notesText(ENHANCED)).toContain("## Action items");
    expect(
      screen.getByText("Enhanced by localhost:1234 with qwen3.5-4b"),
    ).toBeInTheDocument();

    // Editable in the same editor, and saved after a pause.
    typeInNotes("Added by hand. ", ENHANCED);
    await advance(800);
    expect(save).toHaveBeenCalledWith(
      "mtg-standup",
      expect.stringContaining("Added by hand."),
    );
    expect((await mockApi.getEnhancedNotes("mtg-standup"))?.edited).toBe(true);
  });

  test("My notes stay editable while it runs", async () => {
    reset();
    await openMeeting();
    await press(enhanceButton());
    await press(tab("My notes")!);
    expect(queryNotesEditor()?.state.readOnly).toBe(false);
    expect(queryNotesEditor(ENHANCED)?.state.readOnly).toBe(true);
    typeInNotes("more ");
    expect(notesText()).toContain("more ");
  });

  test("shows the section count for a long meeting", async () => {
    reset();
    await openMeeting("mtg-planning");
    await press(enhanceButton());
    expect(screen.getByText(/Section 1 of 3/)).toBeInTheDocument();
    await advance(RUN);
  });

  test("Cancel stops it; with no earlier notes the switch goes away", async () => {
    reset();
    await openMeeting();
    await press(enhanceButton());
    await advance(STEP);
    await press(screen.getByRole("button", { name: "Cancel" }));
    expect(tab("Enhanced")).toBeNull();
    expect(enhanceButton()).toHaveTextContent("Enhance notes");
    expect(enhanceButton()).toBeEnabled();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  test("a failed run says why, and can be tried again", async () => {
    reset();
    mockApi.mock.failNextEnhance("The notes model ran out of memory.");
    await openMeeting();
    await press(enhanceButton());
    await advance(RUN);
    expect(
      screen.getByText("Enhancing stopped: The notes model ran out of memory."),
    ).toBeInTheDocument();
    await press(screen.getByRole("button", { name: "Retry" }));
    expect(enhanceButton()).toHaveTextContent("Enhancing…");
    await advance(RUN);
  });

  test("a meeting that starts cancels it, and the view says so", async () => {
    reset();
    await openMeeting();
    await press(enhanceButton());
    await mockApi.startMeeting();
    await advance();
    expect(
      screen.getByText(`Enhancing stopped: ${MOCK_CANCELLED_BY_MEETING}`),
    ).toBeInTheDocument();
    expect(enhanceButton()).toBeDisabled();
  });

  test("a refusal is shown in place", async () => {
    reset({
      settings: { notesSource: { kind: "file", path: "/gone/model.gguf" } },
    });
    await openMeeting();
    await press(enhanceButton());
    expect(
      screen.getByText(
        "Could not enhance the notes: Model file not found: /gone/model.gguf",
      ),
    ).toBeInTheDocument();
  });
});

describe("the switch", () => {
  test("opens on Enhanced when there are enhanced notes, with where they were made", async () => {
    reset({ meetings: seedMeetingsEnhanced });
    await openMeeting("mtg-standup");
    expect(tab("Enhanced")).toHaveAttribute("aria-selected", "true");
    expect(tab("My notes")).toHaveAttribute("aria-selected", "false");
    expect(notesText(ENHANCED)).toContain("## Decisions");
    expect(
      screen.getByText("Enhanced on this Mac with Qwen3.5 4B"),
    ).toBeInTheDocument();

    await press(tab("My notes")!);
    expect(tab("My notes")).toHaveAttribute("aria-selected", "true");
    expect(notesText()).toContain("Export work is **merged**");
  });

  test("editing my notes marks the enhanced notes out of date", async () => {
    reset({ meetings: seedMeetingsEnhanced });
    await openMeeting("mtg-standup");
    await press(tab("My notes")!);
    typeInNotes("x");
    await advance(800);
    expect(topBar().getByText("Out of date")).toBeInTheDocument();
  });
});

describe("questions before a run", () => {
  test("edited enhanced notes are replaced only after a yes", async () => {
    reset({ meetings: seedMeetingsEnhanced });
    await openMeeting("mtg-planning");
    await press(enhanceButton());
    expect(dialog()).toHaveAccessibleName(
      "Replace your edited enhanced notes?",
    );
    await press(within(dialog()!).getByRole("button", { name: "Cancel" }));
    expect(dialog()).toBeNull();
    expect(enhanceButton()).toHaveTextContent("Re-enhance");

    await press(enhanceButton());
    await press(within(dialog()!).getByRole("button", { name: "Replace" }));
    expect(enhanceButton()).toHaveTextContent("Enhancing…");
    await advance(RUN);
    expect((await mockApi.getEnhancedNotes("mtg-planning"))?.edited).toBe(
      false,
    );
  });

  test("a new host is named and approved once, then the run starts", async () => {
    reset({ settings: { notesSource: MOCK_LAN_SERVER } });
    const approve = vi.spyOn(mockApi, "approveHost");
    await openMeeting();
    await press(enhanceButton());
    expect(dialog()).toHaveAccessibleName(
      "Send this meeting to studio.local:1234?",
    );
    await press(within(dialog()!).getByRole("button", { name: "Send" }));
    expect(approve).toHaveBeenCalledWith("studio.local:1234");
    expect(dialog()).toBeNull();
    expect(enhanceButton()).toHaveTextContent("Enhancing…");
    await advance(RUN);

    // Asked once: the next run goes straight on.
    await press(enhanceButton());
    expect(dialog()).toBeNull();
    expect(enhanceButton()).toHaveTextContent("Enhancing…");
    await advance(RUN);
  });
});

test("Home marks meetings that have enhanced notes", async () => {
  reset({ meetings: seedMeetingsEnhanced });
  renderShell();
  await advance();
  const rows = screen.getAllByRole("listitem");
  const marked = rows.filter((row) => within(row).queryByText("Enhanced"));
  expect(marked.map((row) => row.textContent)).toEqual([
    expect.stringMatching(/^Standup/),
    expect.stringMatching(/^Quarterly planning/),
  ]);
});
