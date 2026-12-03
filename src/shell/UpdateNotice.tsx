import { useState } from "react";
import { Button, InlineError } from "../components";
import { errorMessage } from "../lib/errors";
import { useModelLibrary } from "../state/modelLibrary";
import { useRecording } from "../state/recording";
import {
  downloadingText,
  installStep,
  offeredUpdate,
  useUpdates,
} from "../state/updates";
import styles from "./UpdateNotice.module.css";

/**
 * One line above the recording bar about new versions (issue 046). Until the
 * user answers, it asks whether Mneme may check GitHub once a day. Once a check
 * found a newer version that was not skipped, it offers it: Install downloads
 * it, checks its signature and offers Restart now (issue 047); a release from
 * before 047, or a copy that cannot replace itself, gets Download, which opens
 * the release page in the browser. Skip this version never offers it again,
 * Later hides it until the app restarts.
 */
export function UpdateNotice() {
  const updates = useUpdates();
  const recording = useRecording();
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
  const step = installStep(status, update);
  const recordingBusy =
    recording.state.status !== "idle" || recording.state.starting;

  let message: string;
  switch (step.kind) {
    case "downloading":
      message = downloadingText(update.version, step.percent);
      break;
    case "ready":
      message = recordingBusy
        ? `Mneme ${update.version} is ready. Restart once the recording has stopped.`
        : `Mneme ${update.version} is ready. Mneme will close and open again.`;
      break;
    case "failed":
      message = `Mneme ${update.version} could not be installed: ${step.error}`;
      break;
    default:
      message = `Mneme ${update.version}${update.prerelease ? " (beta)" : ""} is available. You have ${status.currentVersion}.`;
  }

  const later = (
    <Button
      variant="plain"
      size="small"
      disabled={busy}
      onClick={() => updates.later(update.version)}
    >
      Later
    </Button>
  );
  const page = (primary: boolean) => (
    <Button
      variant={primary ? "primary" : undefined}
      size="small"
      disabled={busy}
      onClick={() => void act(() => updates.openPage(update.version))}
    >
      Download
    </Button>
  );
  const install = (label: string) => (
    <Button
      variant="primary"
      size="small"
      disabled={busy}
      onClick={() => void act(() => updates.install(update.version))}
    >
      {label}
    </Button>
  );
  const skip = (
    <Button
      size="small"
      disabled={busy}
      onClick={() =>
        void act(() => updateSettings({ skippedVersion: update.version }))
      }
    >
      Skip this version
    </Button>
  );

  return (
    <div className={styles.notice} role="region" aria-label="Update notice">
      <p className={styles.message} aria-live="polite">
        {message}
      </p>
      {error !== null && (
        <InlineError className={styles.error} message={error} />
      )}
      {later}
      {(step.kind === "page" || step.kind === "install") && skip}
      {step.kind === "page" && page(true)}
      {step.kind === "install" && install("Install")}
      {step.kind === "failed" && page(false)}
      {step.kind === "failed" && install("Try again")}
      {step.kind === "ready" && (
        <Button
          variant="primary"
          size="small"
          disabled={busy || recordingBusy}
          onClick={() => void act(() => updates.restart())}
        >
          Restart now
        </Button>
      )}
    </div>
  );
}
