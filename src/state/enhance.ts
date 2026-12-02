// App-wide state of enhanced notes.
//
// `EnhanceProvider` holds the app's one subscription to `api.onEnhanceState`
// and `api.onEnhanceText`. Only one enhancement runs at a time across the
// app, so every meeting view needs to know about all of them: its own, to
// show the text as it streams in, and another meeting's, to say why its
// Enhance button is off.

import { createContext, useContext } from "react";
import type { EnhanceState } from "../lib/api";

/** What is known about one meeting's enhanced notes since the app opened. */
export interface MeetingEnhance {
  /**
   * Where its enhanced notes stand after the last event that said so (`none`,
   * `done` or `outOfDate`), or undefined when no event has said yet: then the
   * meeting's own `enhanced` field is the one to go by.
   */
  status?: "none" | "done" | "outOfDate";
  /** Why its last run ended without a result, until the next run starts. */
  error: string | null;
  /** The text its latest run has written so far. */
  text: string;
  /** How many runs have finished for it, to know when to read the result again. */
  finished: number;
}

export interface Enhance {
  /** The enhancement in progress, app-wide, or null. */
  running: EnhanceState | null;
  /** What is known about `meetingId`. */
  forMeeting: (meetingId: string) => MeetingEnhance;
}

export const NOTHING_KNOWN: MeetingEnhance = {
  error: null,
  text: "",
  finished: 0,
};

/** What the provider keeps. */
export interface TrackedEnhance {
  running: EnhanceState | null;
  meetings: ReadonlyMap<string, MeetingEnhance>;
}

export const NOTHING_TRACKED: TrackedEnhance = {
  running: null,
  meetings: new Map(),
};

function withMeeting(
  tracked: TrackedEnhance,
  meetingId: string,
  change: (before: MeetingEnhance) => MeetingEnhance,
): ReadonlyMap<string, MeetingEnhance> {
  const meetings = new Map(tracked.meetings);
  meetings.set(
    meetingId,
    change(tracked.meetings.get(meetingId) ?? NOTHING_KNOWN),
  );
  return meetings;
}

/** What is known after one `onEnhanceState` event. Never changes `tracked`. */
export function applyEnhanceState(
  tracked: TrackedEnhance,
  state: EnhanceState,
): TrackedEnhance {
  const id = state.meetingId;
  if (state.status === "running") {
    // A run that starts forgets the last one's error and text.
    const starts = tracked.running?.meetingId !== id;
    return {
      running: state,
      meetings: starts
        ? withMeeting(tracked, id, (before) => ({
            ...before,
            error: null,
            text: "",
          }))
        : tracked.meetings,
    };
  }
  const running = tracked.running?.meetingId === id ? null : tracked.running;
  if (state.status === "error") {
    return {
      running,
      meetings: withMeeting(tracked, id, (before) => ({
        ...before,
        error: state.error?.trim() || "The notes model stopped.",
      })),
    };
  }
  const status = state.status;
  return {
    running,
    meetings: withMeeting(tracked, id, (before) => ({
      ...before,
      status,
      error: null,
      finished: status === "done" ? before.finished + 1 : before.finished,
    })),
  };
}

/** What is known after one `onEnhanceText` event. */
export function applyEnhanceText(
  tracked: TrackedEnhance,
  { meetingId, text }: { meetingId: string; text: string },
): TrackedEnhance {
  return {
    ...tracked,
    meetings: withMeeting(tracked, meetingId, (before) => ({
      ...before,
      text,
    })),
  };
}

export const EnhanceContext = createContext<Enhance | null>(null);

export function useEnhance(): Enhance {
  const enhance = useContext(EnhanceContext);
  if (enhance === null) {
    throw new Error("useEnhance needs an EnhanceProvider above it.");
  }
  return enhance;
}
