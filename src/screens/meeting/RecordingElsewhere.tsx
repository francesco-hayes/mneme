import { useState } from "react";
import { Button, ConfirmDialog, WarningIcon } from "../../components";
import { api, type RecordingOn } from "../../lib/api";
import { cx } from "../../lib/cx";
import { errorMessage } from "../../lib/errors";
import { formatAgo } from "../../lib/format";
import notices from "./notices.module.css";

export interface RecordingElsewhereProps {
  meetingId: string;
  title: string;
  /** Which Mac is recording it, as the meeting said when it was read. */
  on: RecordingOn;
  /** The meeting was marked interrupted: read it again, now editable. */
  onMarked: () => void;
}

/**
 * Says that another Mac on a synced meetings folder is recording this
 * meeting, so it can be read here but not changed (issue 058).
 *
 * Once that Mac has been quiet for five minutes it offers Mark as
 * interrupted, which asks first: from here a Mac that is asleep, offline or
 * slow to sync looks the same as one whose battery died, and only the user
 * knows which. Nothing is marked by itself.
 */
export function RecordingElsewhere({
  meetingId,
  title,
  on,
  onMarked,
}: RecordingElsewhereProps) {
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const mac = on.name === "" ? "another Mac" : on.name;
  const seen = on.lastSeen === null ? null : formatAgo(on.lastSeen, new Date());

  async function mark() {
    setBusy(true);
    setError(null);
    try {
      await api.markInterrupted(meetingId);
      setAsking(false);
      onMarked();
    } catch (failure) {
      setError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <div role="status" className={cx(notices.notice, notices.warning)}>
        <WarningIcon />
        <span className="selectable">
          {on.stale
            ? `Being recorded on ${mac}, last heard from ${seen ?? "a while ago"}. It can be changed here once that Mac stops recording.`
            : `Being recorded on ${mac}. It can be changed here once that Mac stops recording.`}
        </span>
        {on.stale && (
          <Button variant="plain" size="small" onClick={() => setAsking(true)}>
            Mark as interrupted…
          </Button>
        )}
      </div>
      {asking && (
        <ConfirmDialog
          title={`Mark “${title}” as interrupted?`}
          message={`Only do this if ${mac} is not still recording it. The transcript is kept up to its last line, and the notes can then be changed here.`}
          confirmLabel="Mark as Interrupted"
          busyLabel="Marking…"
          busy={busy}
          error={error}
          onConfirm={() => void mark()}
          onCancel={() => {
            setAsking(false);
            setError(null);
          }}
        />
      )}
    </>
  );
}
