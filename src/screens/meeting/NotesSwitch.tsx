import { type KeyboardEvent, useRef } from "react";
import { cx } from "../../lib/cx";
import notices from "./notices.module.css";
import styles from "./NotesSwitch.module.css";

export type NotesSide = "mine" | "enhanced";

const SIDES: readonly { side: NotesSide; label: string }[] = [
  { side: "mine", label: "My notes" },
  { side: "enhanced", label: "Enhanced" },
];

export interface NotesSwitchProps {
  value: NotesSide;
  onChange: (side: NotesSide) => void;
  /** The ids of the two panels and of the two tabs, by side. */
  panelIds: Record<NotesSide, string>;
  tabIds: Record<NotesSide, string>;
}

/**
 * My notes or Enhanced, above the editor: a segmented control, read out as
 * tabs. The arrow keys move between the two, as in any tab list.
 */
export function NotesSwitch({
  value,
  onChange,
  panelIds,
  tabIds,
}: NotesSwitchProps) {
  const list = useRef<HTMLDivElement>(null);

  function onKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    const next = value === "mine" ? "enhanced" : "mine";
    onChange(next);
    list.current
      ?.querySelector<HTMLButtonElement>(`#${CSS.escape(tabIds[next])}`)
      ?.focus();
  }

  return (
    <div className={cx(notices.notice, styles.bar)}>
      <div
        ref={list}
        role="tablist"
        aria-label="Which notes"
        className={styles.segments}
        onKeyDown={onKeyDown}
      >
        {SIDES.map(({ side, label }) => (
          <button
            key={side}
            id={tabIds[side]}
            type="button"
            role="tab"
            aria-selected={value === side}
            aria-controls={panelIds[side]}
            tabIndex={value === side ? 0 : -1}
            className={styles.segment}
            onClick={() => onChange(side)}
          >
            {label}
          </button>
        ))}
      </div>
    </div>
  );
}
