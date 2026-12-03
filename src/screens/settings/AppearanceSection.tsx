import { useId, useState } from "react";
import { ChevronUpDownIcon, Group, GroupRow, Section } from "../../components";
import {
  type Appearance,
  APPEARANCES,
  readAppearance,
  saveAppearance,
} from "../../lib/appearance";
import styles from "./AppearanceSection.module.css";

const LABELS: Record<Appearance, string> = {
  system: "Match system",
  light: "Light",
  dark: "Dark",
};

/**
 * Light, dark, or whatever the system is set to (the default). Changes at
 * once and is kept on this Mac (see lib/appearance.ts).
 */
export function AppearanceSection() {
  const labelId = useId();
  const [appearance, setAppearance] = useState(readAppearance);

  return (
    <Section title="Appearance">
      <Group>
        <GroupRow
          label="Theme"
          labelId={labelId}
          description="Match system follows your Mac's light or dark setting."
        >
          <span className={styles.field}>
            <select
              className={styles.select}
              aria-labelledby={labelId}
              value={appearance}
              onChange={(event) => {
                const choice = event.target.value as Appearance;
                setAppearance(choice);
                saveAppearance(choice);
              }}
            >
              {APPEARANCES.map((choice) => (
                <option key={choice} value={choice}>
                  {LABELS[choice]}
                </option>
              ))}
            </select>
            <ChevronUpDownIcon />
          </span>
        </GroupRow>
      </Group>
    </Section>
  );
}
