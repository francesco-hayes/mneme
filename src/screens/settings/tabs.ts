// Which tab of Settings holds which part of it.

import type { SettingsSection } from "../../state/navigation";

/** The tabs of Settings, in the order they are shown. */
export const TABS = [
  { id: "general", label: "General" },
  { id: "recording", label: "Recording" },
  { id: "notes-ai", label: "Notes & AI" },
  { id: "updates", label: "Updates" },
] as const;

export type SettingsTab = (typeof TABS)[number]["id"];

const TAB_OF: Record<SettingsSection, SettingsTab> = {
  storage: "general",
  editor: "general",
  appearance: "general",
  transcription: "recording",
  microphone: "recording",
  shortcut: "recording",
  "notes-model": "notes-ai",
  updates: "updates",
};

/** The tab that holds a part of Settings. */
export function tabOf(section: SettingsSection): SettingsTab {
  return TAB_OF[section];
}
