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
  /** Starts downloading the version to install it (issue 047). Rejects with the reason. */
  install: (version: string) => Promise<void>;
  /** Installs the downloaded version and restarts Mneme. Rejects with the reason. */
  restart: () => Promise<void>;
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

/**
 * Where installing `update` from inside the app stands (issue 047):
 * - `page`: it can only be downloaded from its page (a release from before
 *   047, or this copy cannot replace itself: `installBlocked` says why);
 * - `install`: Install would download it;
 * - `downloading`, with how far along, when the size is known;
 * - `ready`: downloaded and checked, Restart now installs it;
 * - `failed`, with why.
 */
export type InstallStep =
  | { kind: "page" }
  | { kind: "install" }
  | { kind: "downloading"; percent: number | null }
  | { kind: "ready" }
  | { kind: "failed"; error: string };

export function installStep(
  status: UpdateStatus | null,
  update: UpdateInfo,
): InstallStep {
  const install = status?.install ?? null;
  if (install !== null && install.version === update.version) {
    switch (install.state) {
      case "downloading":
        return {
          kind: "downloading",
          percent:
            install.totalBytes !== null && install.totalBytes > 0
              ? Math.min(
                  100,
                  Math.floor(
                    (install.receivedBytes / install.totalBytes) * 100,
                  ),
                )
              : null,
        };
      case "ready":
        return { kind: "ready" };
      case "failed":
        return { kind: "failed", error: install.error ?? "The update failed." };
    }
  }
  if (update.installable && (status?.installBlocked ?? null) === null) {
    return { kind: "install" };
  }
  return { kind: "page" };
}

/** "Downloading Mneme 0.3.0… 40%", or without the percentage until it is known. */
export function downloadingText(
  version: string,
  percent: number | null,
): string {
  return `Downloading Mneme ${version}…${percent === null ? "" : ` ${percent}%`}`;
}
