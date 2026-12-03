import { useState } from "react";
import { Button, InlineError } from "../components";
import { errorMessage } from "../lib/errors";
import { useModelLibrary } from "../state/modelLibrary";
import { offeredUpdate, useUpdates } from "../state/updates";
import styles from "./UpdateNotice.module.css";

/**
 * One line above the recording bar about new versions (issue 046). Until the
 * user answers, it asks whether Mneme may check GitHub once a day. Once a check
 * found a newer version that was not skipped, it offers it: Download opens the
 * release page in the browser, Skip this version never offers it again, Later
 * hides it until the app restarts. Nothing is downloaded by Mneme itself.
 */
export function UpdateNotice() {
  const updates = useUpdates();
  const { updateSettings } = useModelLibrary();
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const { status } = updates;
  if (status === null) return null;

  const act = async (run: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await run();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };

  if (status.automaticChecks === null) {
    return (
      <div className={styles.notice} role="region" aria-label="Update notice">
        <p className={styles.message}>
          Get told when a new version of Mneme is out? Mneme would ask GitHub
          once a day. Nothing about you or your meetings is sent.
        </p>
        {error !== null && (
          <InlineError className={styles.error} message={error} />
        )}
        <Button
          size="small"
          disabled={busy}
          onClick={() =>
            void act(() => updateSettings({ updateChecks: false }))
          }
        >
          Not now
        </Button>
        <Button
          variant="primary"
          size="small"
          disabled={busy}
          onClick={() => void act(() => updateSettings({ updateChecks: true }))}
        >
          Turn on
        </Button>
      </div>
    );
  }

  const update = offeredUpdate(status, updates.laterVersion);
  if (update === null) return null;

  return (
    <div className={styles.notice} role="region" aria-label="Update notice">
      <p className={styles.message}>
        Mneme {update.version}
        {update.prerelease ? " (beta)" : ""} is available. You have{" "}
        {status.currentVersion}.
      </p>
      {error !== null && (
        <InlineError className={styles.error} message={error} />
      )}
      <Button
        variant="plain"
        size="small"
        disabled={busy}
        onClick={() => updates.later(update.version)}
      >
        Later
      </Button>
      <Button
        size="small"
        disabled={busy}
        onClick={() =>
          void act(() => updateSettings({ skippedVersion: update.version }))
        }
      >
        Skip this version
      </Button>
      <Button
        variant="primary"
        size="small"
        disabled={busy}
        onClick={() => void act(() => updates.openPage(update.version))}
      >
        Download
      </Button>
    </div>
  );
}
