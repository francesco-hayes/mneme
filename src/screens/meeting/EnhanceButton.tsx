import { useId } from "react";
import { Button, SparkleIcon } from "../../components";
import styles from "./EnhanceButton.module.css";

/**
 * Why the button is off, when it is: a meeting is being recorded, another
 * meeting's notes are being enhanced, or this meeting's are.
 */
export type EnhanceBlock = "recording" | "elsewhere" | "running" | null;

export interface EnhanceButtonProps {
  /** Whether the meeting has enhanced notes: the button then reads Re-enhance. */
  hasEnhanced: boolean;
  /** The enhanced notes were made from notes or a transcript that changed since. */
  outOfDate: boolean;
  block: EnhanceBlock;
  /** A press is being answered: the button waits. */
  busy?: boolean;
  onClick: () => void;
}

const REASONS: Record<
  Exclude<EnhanceBlock, null>,
  [short: string, long: string]
> = {
  recording: [
    "Not while recording",
    "Mneme does not enhance notes while a meeting is being recorded.",
  ],
  elsewhere: [
    "Enhancing another meeting",
    "Another meeting's notes are being enhanced. One runs at a time.",
  ],
  running: ["", "This meeting's notes are being enhanced."],
};

/**
 * The top bar's way to enhanced notes: Enhance notes before the first run,
 * Re-enhance after, with "Out of date" beside it when the notes or the
 * transcript have changed since. When it is off, the reason is said beside
 * it, in a word or two, and in full on hover.
 */
export function EnhanceButton({
  hasEnhanced,
  outOfDate,
  block,
  busy = false,
  onClick,
}: EnhanceButtonProps) {
  const noteId = useId();
  const reason = block === null ? null : REASONS[block];
  const note =
    reason !== null && reason[0] !== ""
      ? reason[0]
      : outOfDate && block === null
        ? "Out of date"
        : null;
  const label =
    block === "running"
      ? "Enhancing…"
      : hasEnhanced
        ? "Re-enhance"
        : "Enhance notes";

  return (
    <span
      className={styles.wrap}
      data-out-of-date={outOfDate && block === null ? "" : undefined}
    >
      {note !== null && (
        <span
          id={noteId}
          className={styles.note}
          data-kind={block === null ? "outOfDate" : "reason"}
          title={
            block === null
              ? "The notes or the transcript changed after these enhanced notes were made."
              : reason?.[1]
          }
        >
          {note}
        </span>
      )}
      <Button
        disabled={block !== null || busy}
        // Also the name when a narrow window shows only the icon.
        title={reason?.[1] ?? (note !== null ? `${label} (${note})` : label)}
        aria-describedby={note !== null ? noteId : undefined}
        onClick={onClick}
      >
        <SparkleIcon />
        <span className={styles.label}>{label}</span>
      </Button>
    </span>
  );
}
