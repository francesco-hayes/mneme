// App-wide update state (issue 046).
//
// `UpdatesProvider` holds the app's one subscription to `api.getUpdateStatus`
// / `api.onUpdateStatus`. The notice above the recording bar and the Updates
// section in Settings read it with `useUpdates`.

import { createContext, useContext } from "react";
import type { UpdateInfo, UpdateStatus } from "../lib/api";

export interface Updates {
  /** The latest status from the backend, or null until the first arrives. */
  status: UpdateStatus | null;
  /** True while Check now waits for GitHub. */
  checking: boolean;
  /** Why the last Check now failed, or null. */
  checkError: string | null;
  /** Asks GitHub now. Never rejects: a failure is in `checkError`. */
  check: () => Promise<void>;
  /** Opens the version's release page in the browser. Rejects with the reason. */
  openPage: (version: string) => Promise<void>;
  /** The version Later was pressed for: not offered again until the app restarts. */
  laterVersion: string | null;
  later: (version: string) => void;
}

export const UpdatesContext = createContext<Updates | null>(null);

export function useUpdates(): Updates {
  const updates = useContext(UpdatesContext);
  if (updates === null) {
    throw new Error("useUpdates needs an UpdatesProvider above it.");
  }
  return updates;
}

/**
 * The version the notice offers: a newer one that was not skipped and not put
 * off with Later in this run. Null when there is nothing to offer.
 */
export function offeredUpdate(
  status: UpdateStatus | null,
  laterVersion: string | null,
): UpdateInfo | null {
  const update = status?.update ?? null;
  if (update === null || update.skipped) return null;
  if (update.version === laterVersion) return null;
  return update;
}
