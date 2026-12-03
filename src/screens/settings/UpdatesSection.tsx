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
import { useUpdates } from "../../state/updates";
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
 * whether betas count, and Check now. Mneme only tells: Download opens the
 * release page in the browser.
 */
export function UpdatesSection({ settings }: { settings: Settings }) {
  const updates = useUpdates();
  const automatic = useSettingSaver("updateChecks", settings.updateChecks);
  const betas = useSettingSaver("updateBetas", settings.updateBetas);
  const [openError, setOpenError] = useState<string | null>(null);
  const automaticLabel = useId();
  const betasLabel = useId();
  const { status } = updates;
  const update = status?.checked === true ? status.update : null;

  const download = async (version: string) => {
    setOpenError(null);
    try {
      await updates.openPage(version);
    } catch (failure) {
      setOpenError(errorMessage(failure));
    }
  };

  return (
    <Section
      title="Updates"
      description="Mneme tells you about a new version and never installs one itself. You download it from GitHub, as you did this one."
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
          description={<span aria-live="polite">{checkResult(status)}</span>}
          below={
            (updates.checkError !== null || openError !== null) && (
              <InlineError
                className={styles.message}
                message={updates.checkError ?? openError ?? ""}
              />
            )
          }
        >
          <span className={styles.actions}>
            {update !== null && (
              <Button
                variant="primary"
                size="small"
                onClick={() => void download(update.version)}
              >
                Download {update.version}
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
