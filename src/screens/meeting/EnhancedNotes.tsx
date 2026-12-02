import { useCallback, useEffect, useState, useSyncExternalStore } from "react";
import { Button, InlineError, WarningIcon } from "../../components";
import { NotesEditor } from "../../editor/NotesEditor";
import { api, type EnhancedNotes, type EnhanceState } from "../../lib/api";
import { cx } from "../../lib/cx";
import { errorMessage } from "../../lib/errors";
import { formatElapsed } from "../../lib/format";
import { whereItRan } from "../../lib/notesSource";
import { useLoad } from "../../lib/useLoad";
import { useWindowEvent } from "../../lib/useWindowEvent";
import styles from "./EnhancedNotes.module.css";
import { enhancedAutosave } from "./enhancedAutosave";
import notices from "./notices.module.css";

const LABEL = "Enhanced notes";

export interface EnhancedNotesViewProps {
  meetingId: string;
  /** This meeting's enhancement in progress, or null. */
  running: EnhanceState | null;
  /** The text the run has written so far. */
  streamedText: string;
  /** Changes each time a run finishes, to read the new notes. */
  version: number;
  spellcheck: boolean;
}

/**
 * The Enhanced side of the notes switch. While a run is going: its progress
 * ("Enhancing… 1:12", the section when a long meeting is split), Cancel, and
 * the text as it is written. Otherwise the enhanced notes in the same editor
 * as the meeting's own notes, saved as they are typed, with where they were
 * made under them.
 */
export function EnhancedNotesView({
  meetingId,
  running,
  streamedText,
  version,
  spellcheck,
}: EnhancedNotesViewProps) {
  if (running !== null) {
    return <Streaming state={running} text={streamedText} />;
  }
  return (
    <SavedEnhancedNotes
      // A finished run is new text: a new editor.
      key={version}
      meetingId={meetingId}
      spellcheck={spellcheck}
    />
  );
}

function Streaming({ state, text }: { state: EnhanceState; text: string }) {
  const [cancelling, setCancelling] = useState(false);
  const [cancelError, setCancelError] = useState<string | null>(null);

  async function cancel() {
    setCancelling(true);
    setCancelError(null);
    try {
      await api.cancelEnhance();
    } catch (failure) {
      setCancelError(errorMessage(failure));
      setCancelling(false);
    }
  }

  const section =
    state.section !== undefined && state.section.count > 1
      ? ` · Section ${state.section.index} of ${state.section.count}`
      : "";

  return (
    <>
      <div className={cx(notices.notice, styles.progress)}>
        <span role="status" className={styles.progressText}>
          Enhancing… {formatElapsed(state.elapsedSecs)}
          {section}
        </span>
        <Button
          variant="plain"
          size="small"
          disabled={cancelling}
          onClick={() => void cancel()}
        >
          {cancelling ? "Cancelling…" : "Cancel"}
        </Button>
      </div>
      {cancelError !== null && (
        <InlineError
          className={notices.notice}
          message={`Could not cancel: ${cancelError}`}
        />
      )}
      <NotesEditor
        initialText={text}
        text={text}
        readOnly
        onChange={() => {}}
        label={LABEL}
        placeholder="Reading the notes and the transcript…"
      />
    </>
  );
}

/** Read when it mounts, which is again after every finished run (see its `key`). */
function SavedEnhancedNotes({
  meetingId,
  spellcheck,
}: {
  meetingId: string;
  spellcheck: boolean;
}) {
  const load = useCallback(() => api.getEnhancedNotes(meetingId), [meetingId]);
  const notes = useLoad(load);

  if (notes.status === "error") {
    return (
      <InlineError
        className={notices.notice}
        message={`Could not read the enhanced notes: ${notes.message}`}
        onRetry={notes.reload}
      />
    );
  }
  if (notes.status === "loading" || notes.data === null) return null;
  return (
    <EnhancedEditor
      meetingId={meetingId}
      notes={notes.data}
      spellcheck={spellcheck}
    />
  );
}

function EnhancedEditor({
  meetingId,
  notes,
  spellcheck,
}: {
  meetingId: string;
  notes: EnhancedNotes;
  spellcheck: boolean;
}) {
  const [{ saver, initialText }] = useState(() => {
    const saver = enhancedAutosave(meetingId, notes.text);
    return { saver, initialText: saver.text };
  });
  const status = useSyncExternalStore(saver.subscribe, () => saver.status);

  useEffect(() => () => void saver.flush(), [saver]);
  useWindowEvent("pagehide", () => void saver.flush());

  return (
    <>
      {status.state === "failed" && (
        <div role="status" className={cx(notices.notice, notices.warning)}>
          <WarningIcon />
          <span className="selectable">
            Enhanced notes not saved yet, still trying: {status.message}
          </span>
          <Button
            variant="plain"
            size="small"
            onClick={() => void saver.flush()}
          >
            Try now
          </Button>
        </div>
      )}
      <NotesEditor
        initialText={initialText}
        onChange={(text) => saver.change(text)}
        onBlur={() => void saver.flush()}
        label={LABEL}
        placeholder="Enhanced notes"
        spellcheck={spellcheck}
      />
      <p className={cx(notices.notice, notices.quiet, styles.ranOn)}>
        {whereItRan(notes)}
      </p>
    </>
  );
}
