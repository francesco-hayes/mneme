import { useId, useState } from "react";
import {
  Button,
  Group,
  GroupRow,
  InlineError,
  Section,
} from "../../components";
import type { Settings, UpdateStatus } from "../../lib/api";
import { errorMessage } from "../../lib/errors";
import { useRecording } from "../../state/recording";
import { downloadingText, installStep, useUpdates } from "../../state/updates";
import { useSettingSaver } from "./useSettingSaver";
import styles from "./UpdatesSection.module.css";

/** What the last check found, in one line. */
function checkResult(status: UpdateStatus | null): string {
  if (status === null || !status.checked) {
    return "Check now asks GitHub once, whatever the switch above says.";
  }
  const { update } = status;
  if (update === null) return "You have the latest version.";
  const beta = update.prerelease ? " (beta)" : "";
  const skipped = update.skipped ? " You chose to skip it." : "";
  return `Mneme ${update.version}${beta} is available.${skipped}`;
}

/**
 * Updates (issue 046): whether Mneme asks GitHub once a day for a new version,
 * whether betas count, and Check now. Install downloads the version, checks
 * its signature and offers Restart now (issue 047); Download opens the release
 * page in the browser where Install is not possible.
 */
export function UpdatesSection({ settings }: { settings: Settings }) {
  const updates = useUpdates();
  const recording = useRecording();
  const automatic = useSettingSaver("updateChecks", settings.updateChecks);
  const betas = useSettingSaver("updateBetas", settings.updateBetas);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const automaticLabel = useId();
  const betasLabel = useId();
  const { status } = updates;
  const update = status?.checked === true ? status.update : null;

  const act = async (run: () => Promise<unknown>) => {
    setBusy(true);
    setActionError(null);
    try {
      await run();
    } catch (failure) {
      setActionError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  };
  const step = update === null ? null : installStep(status, update);
  const recordingBusy =
    recording.state.status !== "idle" || recording.state.starting;

  let progress: string | null = null;
  if (update !== null && step !== null) {
    if (step.kind === "downloading") {
      progress = downloadingText(update.version, step.percent);
    } else if (step.kind === "ready") {
      progress = recordingBusy
        ? "Downloaded. Restart once the recording has stopped."
        : "Downloaded. Restart now installs it: Mneme closes and opens again.";
    } else if (step.kind === "failed") {
      progress = `It could not be installed: ${step.error}`;
    } else if (step.kind === "page" && status?.installBlocked) {
      progress = status.installBlocked;
    }
  }
  const shownError = updates.checkError ?? actionError;

  return (
    <Section
      title="Updates"
      description="Mneme tells you when a new version is out. Install downloads it from GitHub, checks it was signed by Mneme, and installs it when you restart."
    >
      <Group>
        <GroupRow
          label="Check for updates automatically"
          labelId={automaticLabel}
          description="Once a day, Mneme asks GitHub whether a new version is out. Nothing about you or your meetings is sent."
          below={
            automatic.error !== null && (
              <InlineError
                className={styles.message}
                message={`Could not change the update check: ${automatic.error}`}
              />
            )
          }
        >
          <input
            type="checkbox"
            role="switch"
            aria-labelledby={automaticLabel}
            checked={automatic.value === true}
            onChange={(event) => void automatic.save(event.target.checked)}
          />
        </GroupRow>
        <GroupRow
          label="Include betas"
          labelId={betasLabel}
          description="Also tell you about test versions, which can have rough edges."
          below={
            betas.error !== null && (
              <InlineError
                className={styles.message}
                message={`Could not change betas: ${betas.error}`}
              />
            )
          }
        >
          <input
            type="checkbox"
            role="switch"
            aria-labelledby={betasLabel}
            checked={betas.value}
            onChange={(event) => void betas.save(event.target.checked)}
          />
        </GroupRow>
        <GroupRow
          label={
            status === null
              ? "Mneme"
              : `You have Mneme ${status.currentVersion}`
          }
          description={
            <span aria-live="polite">
              {checkResult(status)}
              {progress !== null && ` ${progress}`}
            </span>
          }
          below={
            shownError !== null && (
              <InlineError className={styles.message} message={shownError} />
            )
          }
        >
          <span className={styles.actions}>
            {update !== null &&
              (step?.kind === "page" || step?.kind === "failed") && (
                <Button
                  variant={step.kind === "page" ? "primary" : undefined}
                  size="small"
                  disabled={busy}
                  onClick={() =>
                    void act(() => updates.openPage(update.version))
                  }
                >
                  Download {update.version}
                </Button>
              )}
            {update !== null &&
              (step?.kind === "install" || step?.kind === "failed") && (
                <Button
                  variant="primary"
                  size="small"
                  disabled={busy}
                  onClick={() =>
                    void act(() => updates.install(update.version))
                  }
                >
                  {step.kind === "failed"
                    ? "Try again"
                    : `Install ${update.version}`}
                </Button>
              )}
            {step?.kind === "ready" && (
              <Button
                variant="primary"
                size="small"
                disabled={busy || recordingBusy}
                onClick={() => void act(() => updates.restart())}
              >
                Restart now
              </Button>
            )}
            <Button
              size="small"
              disabled={updates.checking}
              onClick={() => void updates.check()}
            >
              {updates.checking ? "Checking…" : "Check now"}
            </Button>
          </span>
        </GroupRow>
      </Group>
    </Section>
  );
}
