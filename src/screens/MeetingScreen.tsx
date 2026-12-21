import { useCallback, useEffect, useId, useRef, useState } from "react";
import {
  Button,
  InlineError,
  Screen,
  TranscriptIcon,
  WarningIcon,
} from "../components";
import type { NotesEditorHandle } from "../editor/NotesEditor";
import { api, type Meeting } from "../lib/api";
import { cx } from "../lib/cx";
import { errorMessage } from "../lib/errors";
import { useLoad } from "../lib/useLoad";
import { useWindowEvent } from "../lib/useWindowEvent";
import { useEnhance } from "../state/enhance";
import { useModelLibrary } from "../state/modelLibrary";
import { useRecording } from "../state/recording";
import { type EnhanceBlock, EnhanceButton } from "./meeting/EnhanceButton";
import { EnhancedNotesView } from "./meeting/EnhancedNotes";
import { EnhanceQuestions } from "./meeting/EnhanceQuestions";
import { MeetingNotes } from "./meeting/MeetingNotes";
import { announceTitle } from "./meeting/notesAutosave";
import { type NotesSide, NotesSwitch } from "./meeting/NotesSwitch";
import notices from "./meeting/notices.module.css";
import { RecordingElsewhere } from "./meeting/RecordingElsewhere";
import { TitleField } from "./meeting/TitleField";
import { TranscriptButton } from "./meeting/TranscriptButton";
import { TranscriptPane } from "./meeting/TranscriptPane";
import { isTranscriptShortcut } from "./meeting/transcriptShortcut";
import { useEnhanceAction } from "./meeting/useEnhanceAction";
import { useMeetingPhase } from "./meeting/useMeetingPhase";
import { useTranscript } from "./meeting/useTranscript";
import styles from "./MeetingScreen.module.css";

/**
 * One meeting: its title in the top bar and its notes filling the window.
 *
 * While the meeting is being recorded this is the live view, and it is kept
 * quiet: Back, the title, the editor, and the shell's recording bar under
 * them. There is no transcript, no counter and nothing that moves. Stop in
 * the recording bar saves the notes first and leaves this view where it is.
 *
 * After the meeting the layout is the same and the notes still have the whole
 * width. The top bar gains Show in Finder and the Transcript button, which
 * says how many lines there are and opens the transcript in a pane beside the
 * notes. The pane is closed every time a meeting is opened, and stays closed
 * when a recording stops.
 *
 * Enhance notes sits beside the Transcript button. Once a meeting has
 * enhanced notes, or they are being written, a switch above the editor goes
 * between My notes and Enhanced; Enhanced is the side that opens.
 *
 * A meeting that another Mac on a synced meetings folder is recording
 * (`readOnly`, issue 058) opens with its notes and title shown but not
 * editable, no Enhance, and a line saying which Mac has it. Marking it
 * interrupted from there reads it again, now editable.
 */
export function MeetingScreen({ meetingId }: { meetingId: string }) {
  const load = useCallback(() => api.getMeeting(meetingId), [meetingId]);
  const meeting = useLoad(load);
  const { state: recording, isActive } = useRecording();

  if (meeting.status === "error") {
    return (
      <Screen title="Meeting">
        <InlineError
          className={styles.loadError}
          message={`Could not open this meeting: ${meeting.message}`}
          onRetry={meeting.reload}
        />
      </Screen>
    );
  }
  if (meeting.status === "loading") {
    const isLive = isActive && recording.meetingId === meetingId;
    return (
      <Screen layout="fill" settings={!isLive} title={null}>
        {null}
      </Screen>
    );
  }
  return (
    <MeetingView
      // The editor and title read whether they are editable once: a meeting
      // that stops being read-only is opened afresh.
      key={editableKey(meeting.data)}
      opened={meeting.data}
      onReload={meeting.reload}
    />
  );
}

/** A key that changes when the meeting stops being read-only. */
function editableKey(meeting: Meeting): string {
  return meeting.readOnly === true ? "read-only" : "editable";
}

/** The view of a meeting that has been read. `opened` is the copy it opened with. */
function MeetingView({
  opened,
  onReload,
}: {
  opened: Meeting;
  onReload: () => void;
}) {
  const meetingId = opened.id;
  // Another Mac is recording it: shown, not changed.
  const readOnly = opened.readOnly === true;
  const { phase, isLive, meeting, lineCount } = useMeetingPhase(opened);
  const transcript = useTranscript(meetingId);
  const { state: recording, isActive: anyRecording } = useRecording();
  const enhanceState = useEnhance();
  const enhanceAction = useEnhanceAction(meetingId);
  const spellcheck = useModelLibrary().settings?.spellcheck ?? false;
  // A channel that is not being recorded (system audio refused, say): said
  // for as long as this meeting records.
  const channelWarning =
    isLive && recording.meetingId === meetingId ? recording.warning : null;

  // Closed whenever a meeting is opened, and nothing but the user opens it.
  const [paneOpen, setPaneOpen] = useState(false);
  const [renameError, setRenameError] = useState<string | null>(null);
  const [finderError, setFinderError] = useState<string | null>(null);
  const editor = useRef<NotesEditorHandle>(null);
  const transcriptButton = useRef<HTMLButtonElement>(null);
  const transcriptScroll = useRef(0);
  const paneId = useId();

  const isAfter = phase === "after";
  const transcriptLoad = transcript.load;
  // Once the lines are here, their number is the one that counts.
  const knownLineCount =
    transcriptLoad.status === "ready" ? transcriptLoad.lines.length : lineCount;

  // Enhanced notes: what the meeting said when it opened, then what the
  // runs since have said.
  const known = enhanceState.forMeeting(meetingId);
  const runningHere =
    enhanceState.running?.meetingId === meetingId ? enhanceState.running : null;
  const enhanced = known.status ?? openedEnhanceStatus(opened);
  const hasEnhanced = enhanced !== "none";
  const enhanceBlock: EnhanceBlock =
    anyRecording || recording.starting
      ? "recording"
      : runningHere !== null
        ? "running"
        : enhanceState.running !== null
          ? "elsewhere"
          : null;
  const showSwitch = isAfter && (hasEnhanced || runningHere !== null);
  const [side, setSide] = useState<NotesSide>(
    hasEnhanced ? "enhanced" : "mine",
  );
  // A run that starts here is shown as it is written.
  const [sawRun, setSawRun] = useState(runningHere !== null);
  if ((runningHere !== null) !== sawRun) {
    setSawRun(runningHere !== null);
    if (runningHere !== null) setSide("enhanced");
  }
  const shownSide: NotesSide = showSwitch ? side : "mine";
  const minePanelId = useId();
  const enhancedPanelId = useId();
  const mineTabId = useId();
  const enhancedTabId = useId();

  // A meeting still on its default title takes the one the enhanced notes
  // suggest: show it once a run has finished.
  const finished = known.finished;
  useEffect(() => {
    if (finished === 0) return;
    let current = true;
    api.getMeeting(meetingId).then(
      (fresh) => {
        if (current) announceTitle(meetingId, fresh.title);
      },
      () => {
        // The title field keeps what it shows.
      },
    );
    return () => {
      current = false;
    };
  }, [finished, meetingId]);

  /** Only reachable after the meeting: from the button, and from the shortcut below. */
  function togglePane() {
    if (paneOpen) {
      // Focus that was in the pane would be lost with it.
      const pane = document.getElementById(paneId);
      if (pane !== null && pane.contains(document.activeElement)) {
        transcriptButton.current?.focus();
      }
      setPaneOpen(false);
    } else {
      transcript.ensureLoaded();
      setPaneOpen(true);
    }
  }

  // On the window, so it works wherever the focus is. A key pressed in the
  // editor reaches the window too: the editor's shadow root does not hold
  // keyboard events back.
  useWindowEvent("keydown", (event) => {
    if (!isAfter || !isTranscriptShortcut(event)) return;
    event.preventDefault();
    togglePane();
  });

  async function showInFinder() {
    setFinderError(null);
    try {
      await api.showInFinder(meetingId);
    } catch (error) {
      setFinderError(errorMessage(error));
    }
  }

  return (
    <Screen
      layout="fill"
      // Nothing to wander off to in the middle of a meeting.
      settings={!isLive}
      title={
        <TitleField
          meetingId={meetingId}
          initialTitle={opened.title}
          onError={setRenameError}
          onDone={() => editor.current?.focus()}
          readOnly={readOnly}
        />
      }
      actions={
        phase === "finishing" ? (
          // Stop was pressed and the last of the audio is being transcribed:
          // the transcript is on its way, and not to be opened yet.
          <Button disabled>
            <TranscriptIcon />
            Finishing transcript…
          </Button>
        ) : (
          isAfter && (
            <>
              <Button variant="plain" onClick={() => void showInFinder()}>
                Show in Finder
              </Button>
              {!readOnly && (
                <EnhanceButton
                  hasEnhanced={hasEnhanced}
                  outOfDate={enhanced === "outOfDate"}
                  block={enhanceBlock}
                  busy={enhanceAction.busy}
                  onClick={() => void enhanceAction.enhance()}
                />
              )}
              <TranscriptButton
                ref={transcriptButton}
                lineCount={knownLineCount}
                expanded={paneOpen}
                controls={paneId}
                onClick={togglePane}
              />
            </>
          )
        )
      }
    >
      <div className={styles.body}>
        <section className={styles.notes} aria-label="Notes">
          {renameError !== null && (
            <InlineError
              className={notices.notice}
              message={`Could not rename the meeting: ${renameError}`}
            />
          )}
          {finderError !== null && (
            <InlineError
              className={notices.notice}
              message={`Could not show the meeting in Finder: ${finderError}`}
            />
          )}
          {channelWarning !== null && (
            <div role="status" className={cx(notices.notice, notices.warning)}>
              <WarningIcon />
              <span className="selectable">{channelWarning}</span>
            </div>
          )}
          {readOnly && opened.recordingOn && (
            <RecordingElsewhere
              meetingId={meetingId}
              title={opened.title}
              on={opened.recordingOn}
              onMarked={onReload}
            />
          )}
          {isAfter && !readOnly && meeting.status === "interrupted" && (
            <p role="note" className={cx(notices.notice, notices.quiet)}>
              The recording ended unexpectedly. The transcript may be
              incomplete.
            </p>
          )}
          {isAfter && enhanceAction.error !== null && (
            <InlineError
              className={notices.notice}
              message={`Could not enhance the notes: ${enhanceAction.error}`}
            />
          )}
          {isAfter && runningHere === null && known.error !== null && (
            <InlineError
              className={notices.notice}
              message={`Enhancing stopped: ${known.error}`}
              onRetry={
                enhanceBlock === null
                  ? () => void enhanceAction.enhance()
                  : undefined
              }
            />
          )}
          {showSwitch && (
            <NotesSwitch
              value={shownSide}
              onChange={setSide}
              panelIds={{ mine: minePanelId, enhanced: enhancedPanelId }}
              tabIds={{ mine: mineTabId, enhanced: enhancedTabId }}
            />
          )}
          <div
            className={styles.side}
            hidden={shownSide !== "mine"}
            {...(showSwitch && {
              id: minePanelId,
              role: "tabpanel",
              "aria-labelledby": mineTabId,
            })}
          >
            <MeetingNotes
              meeting={opened}
              // A meeting that is being recorded is one to write in.
              autoFocus={opened.status === "recording"}
              editorRef={editor}
              readOnly={readOnly}
            />
          </div>
          {showSwitch && (
            <div
              className={styles.side}
              hidden={shownSide !== "enhanced"}
              id={enhancedPanelId}
              role="tabpanel"
              aria-labelledby={enhancedTabId}
            >
              <EnhancedNotesView
                meetingId={meetingId}
                running={runningHere}
                streamedText={known.text}
                version={known.finished}
                spellcheck={spellcheck}
              />
            </div>
          )}
          <EnhanceQuestions action={enhanceAction} />
        </section>
        {isAfter && paneOpen && (
          <TranscriptPane
            id={paneId}
            load={transcriptLoad}
            onRetry={transcript.retry}
            durationSecs={meeting.durationSecs}
            scrollMemo={transcriptScroll}
          />
        )}
      </div>
    </Screen>
  );
}

/** Where a meeting's enhanced notes stood when it was read, leaving runs aside. */
function openedEnhanceStatus(meeting: Meeting): "none" | "done" | "outOfDate" {
  // A backend without enhanced notes yet leaves the fields out.
  const status = meeting.enhanced ?? "none";
  if (status === "running" || status === "error") {
    return meeting.hasEnhanced === true ? "done" : "none";
  }
  return status;
}
