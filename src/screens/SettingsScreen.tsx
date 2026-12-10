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
 * the notes, the global shortcut, light or dark. Recording: the transcription
 * models and which one is the default, and the microphone. Notes & AI: the
 * notes model that enhances notes. Updates. Everything is saved as it is
 * changed. The models, settings and downloads live in the model library, so
 * the screen shows a download exactly where it stands each time it is opened.
 */
export function SettingsScreen({
  section,
}: {
  /**
   * The part to open the tab of, scroll to and explain, when another screen
   * sent the user there.
   */
  section?: SettingsSection;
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
        <SettingsContent settings={library.settings} section={section} />
      )}
    </Screen>
  );
}

function SettingsContent({
  settings,
  section,
}: {
  settings: Settings;
  section?: SettingsSection;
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
    section === undefined ? "general" : tabOf(section),
  );
  // Another screen can point Settings at a part of it while it is open: show
  // that part's tab.
  const [pointedAt, setPointedAt] = useState(section);
  if (section !== pointedAt) {
    setPointedAt(section);
    if (section !== undefined) setTab(tabOf(section));
  }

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
      onSelect={setTab}
      panels={{
        general: (
          <>
            <Part id="notes">
              <Section title="Notes">
                <Group>
                  <MeetingsFolderRow folder={meetingsFolder} />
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
