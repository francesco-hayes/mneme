import { type ReactNode, useEffect, useId, useState } from "react";
import { Group, GroupRow, InlineError, Screen, Section } from "../components";
import type { Settings } from "../lib/api";
import type { SettingsSection } from "../state/navigation";
import { cx } from "../lib/cx";
import { useModelLibrary } from "../state/modelLibrary";
import { AppearanceSection } from "./settings/AppearanceSection";
import { MeetingsFolderRow } from "./settings/MeetingsFolderRow";
import { MicrophoneSection } from "./settings/MicrophoneSection";
import { ModelsSection } from "./settings/ModelsSection";
import { NotesModelSection } from "./settings/NotesModelSection";
import { SettingsTabs } from "./settings/SettingsTabs";
import { ShortcutRecorder } from "./settings/ShortcutRecorder";
import { type SettingsTab, tabOf } from "./settings/tabs";
import { UpdatesSection } from "./settings/UpdatesSection";
import { useSettingSaver } from "./settings/useSettingSaver";
import styles from "./SettingsScreen.module.css";

/**
 * Settings, in four tabs. General: where meetings are saved, spellcheck in
 * the notes, light or dark. Recording: the transcription models and which one
 * is the default, the microphone, and the global shortcut. Notes & AI: the
 * notes model that enhances notes. Updates. It opens on the tab last open,
 * unless a route points it at a part of another. Everything is saved as it is
 * changed. The models, settings and downloads live in the model library, so
 * the screen shows a download exactly where it stands each time it is opened.
 */
export function SettingsScreen({
  section,
  lastTab = "general",
  onTabChange,
}: {
  /**
   * The part to open the tab of, scroll to and explain, when another screen
   * sent the user there.
   */
  section?: SettingsSection;
  /** The tab to open on when no `section` is given: the one last open. */
  lastTab?: SettingsTab;
  /** Told each time another tab is opened, to remember it. */
  onTabChange?: (tab: SettingsTab) => void;
} = {}) {
  const library = useModelLibrary();
  const { load } = library;
  // Read again each time Settings is shown; what was read before stays on
  // screen meanwhile.
  useEffect(() => {
    void load();
  }, [load]);

  return (
    <Screen title="Settings" settings={false}>
      {library.status === "error" ? (
        <InlineError
          className={styles.loadError}
          message={`Could not load the settings: ${library.loadError ?? ""}`}
          onRetry={() => void load()}
        />
      ) : library.settings === null ? (
        <p className={cx(styles.loading, "appears-late")}>Loading settings…</p>
      ) : (
        <SettingsContent
          settings={library.settings}
          section={section}
          lastTab={lastTab}
          onTabChange={onTabChange}
        />
      )}
    </Screen>
  );
}

function SettingsContent({
  settings,
  section,
  lastTab,
  onTabChange,
}: {
  settings: Settings;
  section?: SettingsSection;
  lastTab: SettingsTab;
  onTabChange?: (tab: SettingsTab) => void;
}) {
  const defaultModel = useSettingSaver(
    "defaultModelId",
    settings.defaultModelId,
  );
  const shortcut = useSettingSaver("globalShortcut", settings.globalShortcut);
  const spellcheck = useSettingSaver("spellcheck", settings.spellcheck);
  const microphone = useSettingSaver("microphoneId", settings.microphoneId);
  const meetingsFolder = useSettingSaver("meetingsRoot", settings.meetingsRoot);
  const autoEnhance = useSettingSaver(
    "autoEnhance",
    settings.autoEnhance === true,
  );
  const spellcheckLabel = useId();

  const [tab, setTab] = useState<SettingsTab>(() =>
    section === undefined ? lastTab : tabOf(section),
  );
  function open(next: SettingsTab) {
    setTab(next);
    onTabChange?.(next);
  }
  // Another screen can point Settings at a part of it while it is open: show
  // that part's tab.
  const [pointedAt, setPointedAt] = useState(section);
  if (section !== pointedAt) {
    setPointedAt(section);
    if (section !== undefined) setTab(tabOf(section));
  }
  // A tab a route opened is the one to come back to, too.
  useEffect(() => {
    if (section !== undefined) onTabChange?.(tabOf(section));
  }, [section, onTabChange]);

  // Then bring the part into sight, now that its tab is on screen.
  useEffect(() => {
    if (section === undefined) return;
    document
      .querySelector(`[data-settings-section="${section}"]`)
      ?.scrollIntoView?.({ block: "nearest" });
  }, [section]);

  return (
    <SettingsTabs
      selected={tab}
      onSelect={open}
      panels={{
        general: (
          <>
            <Part id="storage">
              <Section title="Storage">
                <Group>
                  <MeetingsFolderRow folder={meetingsFolder} />
                </Group>
              </Section>
            </Part>
            <Part id="editor">
              <Section title="Editor">
                <Group>
                  <GroupRow
                    label="Check spelling"
                    labelId={spellcheckLabel}
                    description="Underline misspelled words while you type. Nothing is corrected for you."
                    below={
                      spellcheck.error !== null && (
                        <InlineError
                          className={styles.message}
                          message={`Could not change spellcheck: ${spellcheck.error}`}
                        />
                      )
                    }
                  >
                    <input
                      type="checkbox"
                      role="switch"
                      aria-labelledby={spellcheckLabel}
                      checked={spellcheck.value}
                      onChange={(event) =>
                        void spellcheck.save(event.target.checked)
                      }
                    />
                  </GroupRow>
                </Group>
              </Section>
            </Part>
            <Part id="appearance">
              <AppearanceSection />
            </Part>
          </>
        ),
        recording: (
          <>
            <Part id="transcription">
              <ModelsSection defaultModel={defaultModel} />
            </Part>
            <Part id="microphone">
              <MicrophoneSection microphone={microphone} />
            </Part>
            <Part id="shortcut">
              <Section title="Shortcut">
                <Group>
                  <GroupRow
                    label="Start or stop recording"
                    description="A key combination that works from any app."
                  >
                    <ShortcutRecorder
                      value={shortcut.value}
                      saving={shortcut.saving}
                      error={shortcut.error}
                      onChange={(value) => void shortcut.save(value)}
                    />
                  </GroupRow>
                </Group>
              </Section>
            </Part>
          </>
        ),
        "notes-ai": (
          <Part id="notes-model">
            <NotesModelSection
              // A backend without enhanced notes leaves the field out.
              source={settings.notesSource ?? null}
              autoEnhance={autoEnhance}
              focus={section === "notes-model"}
            />
          </Part>
        ),
        updates: (
          <Part id="updates">
            <UpdatesSection settings={settings} />
          </Part>
        ),
      }}
    />
  );
}

/** One part of a tab, which a route can point Settings at. */
function Part({ id, children }: { id: SettingsSection; children: ReactNode }) {
  return (
    <div className={styles.part} data-settings-section={id}>
      {children}
    </div>
  );
}
