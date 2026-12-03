import { type ReactNode, useEffect, useMemo, useState } from "react";
import { api } from "../lib/api";
import {
  applyEnhanceState,
  applyEnhanceText,
  type Enhance,
  EnhanceContext,
  NOTHING_KNOWN,
  NOTHING_TRACKED,
  type TrackedEnhance,
} from "./enhance";

/**
 * Follows every enhancement for as long as the app is open. It sits above the
 * screens (see `App`), so a run started in one meeting is known everywhere.
 */
export function EnhanceProvider({ children }: { children: ReactNode }) {
  const [tracked, setTracked] = useState<TrackedEnhance>(NOTHING_TRACKED);

  useEffect(
    () =>
      api.onEnhanceState((state) =>
        setTracked((before) => applyEnhanceState(before, state)),
      ),
    [],
  );
  useEffect(
    () =>
      api.onEnhanceText((event) =>
        setTracked((before) => applyEnhanceText(before, event)),
      ),
    [],
  );

  const enhance = useMemo<Enhance>(
    () => ({
      running: tracked.running,
      forMeeting: (meetingId) =>
        tracked.meetings.get(meetingId) ?? NOTHING_KNOWN,
    }),
    [tracked],
  );

  return <EnhanceContext value={enhance}>{children}</EnhanceContext>;
}
