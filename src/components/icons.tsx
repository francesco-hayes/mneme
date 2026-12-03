// The app's icons: small inline SVGs that take the color of the text around
// them. They are decoration; the control that holds one carries the label.

import type { ReactNode } from "react";

function Icon({ children }: { children: ReactNode }) {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 16 16"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.5"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
      focusable="false"
    >
      {children}
    </svg>
  );
}

export function ChevronLeftIcon() {
  return (
    <Icon>
      <path d="M10 3 5 8l5 5" />
    </Icon>
  );
}

export function GearIcon() {
  return (
    <Icon>
      {/* Eight teeth: a dashed ring, each dash a sixteenth of the way round. */}
      <circle
        cx="8"
        cy="8"
        r="6"
        strokeWidth="2"
        strokeDasharray="2.356"
        strokeDashoffset="1.178"
        strokeLinecap="butt"
      />
      <circle cx="8" cy="8" r="4.25" />
      <circle cx="8" cy="8" r="1.5" strokeWidth="1.25" />
    </Icon>
  );
}

/** Two chevrons, up and down: a control that opens a list of choices. */
export function ChevronUpDownIcon() {
  return (
    <Icon>
      <path d="m5 6 3-3 3 3M5 10l3 3 3-3" />
    </Icon>
  );
}

export function TrashIcon() {
  return (
    <Icon>
      <path d="M2.75 4.25h10.5M6.25 4.25v-1.5h3.5v1.5M4 4.25l.6 8.5a1 1 0 0 0 1 .95h4.8a1 1 0 0 0 1-.95l.6-8.5M6.75 7v4M9.25 7v4" />
    </Icon>
  );
}

/** Three dots in a row: a menu of more actions. */
export function MoreIcon() {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 16 16"
      fill="currentColor"
      aria-hidden="true"
      focusable="false"
    >
      <circle cx="3.5" cy="8" r="1.25" />
      <circle cx="8" cy="8" r="1.25" />
      <circle cx="12.5" cy="8" r="1.25" />
    </svg>
  );
}

export function PlusIcon() {
  return (
    <Icon>
      <path d="M8 3v10M3 8h10" />
    </Icon>
  );
}

/** A filled square, as on a recorder's stop key. */
export function StopIcon() {
  return (
    <svg
      width="16"
      height="16"
      viewBox="0 0 16 16"
      fill="currentColor"
      aria-hidden="true"
      focusable="false"
    >
      <rect x="4" y="4" width="8" height="8" rx="1.5" />
    </svg>
  );
}

export function WarningIcon() {
  return (
    <Icon>
      <circle cx="8" cy="8" r="6.25" />
      <path d="M8 4.75v3.75M8 11.1v.15" />
    </Icon>
  );
}

/** Lines of speech from two sides: a transcript. */
export function TranscriptIcon() {
  return (
    <Icon>
      <path d="M2.5 4h7M6.5 8h7M2.5 12h7" />
    </Icon>
  );
}

/** A page of notes: a meeting in a list. */
export function NoteIcon() {
  return (
    <Icon>
      <path d="M4 2.5h5.5l3 3V13c0 .3-.2.5-.5.5H4c-.3 0-.5-.2-.5-.5V3c0-.3.2-.5.5-.5z" />
      <path d="M9.5 2.5v3h3M6 8.5h4M6 11h2.5" />
    </Icon>
  );
}

export function ChevronRightIcon() {
  return (
    <Icon>
      <path d="m6 3 5 5-5 5" />
    </Icon>
  );
}

/** A tick: the chosen item in a list, or something that is in place. */
export function CheckIcon() {
  return (
    <Icon>
      <path d="m3.5 8.5 3 3 6-7" />
    </Icon>
  );
}

export function FolderIcon() {
  return (
    <Icon>
      <path d="M2 4.5c0-.6.4-1 1-1h3.2l1.5 1.7H13c.6 0 1 .4 1 1V12c0 .6-.4 1-1 1H3c-.6 0-1-.4-1-1z" />
    </Icon>
  );
}

export function StackIcon() {
  return (
    <Icon>
      <rect x="2.5" y="2.5" width="11" height="11" rx="1.5" />
      <path d="M5 6h6M5 8.5h6M5 11h4" />
    </Icon>
  );
}

export function InboxIcon() {
  return (
    <Icon>
      <path d="M2.5 9.5 4 3.5h8l1.5 6V12c0 .6-.4 1-1 1h-9c-.6 0-1-.4-1-1z" />
      <path d="M2.5 9.5h3l.8 1.5h3.4l.8-1.5h3" />
    </Icon>
  );
}

/** A four-pointed star with a small one beside it: notes made better. */
export function SparkleIcon() {
  return (
    <Icon>
      <path d="M7 2.5 8.2 5.8 11.5 7 8.2 8.2 7 11.5 5.8 8.2 2.5 7 5.8 5.8Z" />
      <path d="M12 10.5v3M10.5 12h3" strokeWidth="1.25" />
    </Icon>
  );
}
