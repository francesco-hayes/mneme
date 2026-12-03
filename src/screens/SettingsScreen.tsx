import { useEffect, useId } from "react";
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
import { ShortcutRecorder } from "./settings/ShortcutRecorder";
import { UpdatesSection } from "./settings/UpdatesSection";
import { useSettingSaver } from "./settings/useSettingSaver";
import styles from "./SettingsScreen.module.css";

/**
 * Settings: the transcription models and which one is the default, the
 * microphone, where meetings are saved, spellcheck in the notes, the notes model that enhances them,
 * the global shortcut, light or dark, and updates. Everything is saved as it is changed. The models, settings
 * and downloads live in the model library, so the screen shows a download
 * exactly where it stands each time it is opened.
 */
export function SettingsScreen({
  section,
}: {
  /** The part to scroll to and explain, when another screen sent the user there. */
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

  return (
    <>
      <ModelsSection defaultModel={defaultModel} />

      <MicrophoneSection microphone={microphone} />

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
              onChange={(event) => void spellcheck.save(event.target.checked)}
            />
          </GroupRow>
        </Group>
      </Section>

      <NotesModelSection
        // A backend without enhanced notes leaves the field out.
        source={settings.notesSource ?? null}
        autoEnhance={autoEnhance}
        focus={section === "notes-model"}
      />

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

      <AppearanceSection />

      <UpdatesSection settings={settings} />
    </>
  );
}
