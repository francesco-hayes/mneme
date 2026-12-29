import { useId, useState } from "react";
import { Button, GroupRow, InlineError } from "../../components";
import { api } from "../../lib/api";
import { errorMessage } from "../../lib/errors";
import { useLibrary } from "../../state/library";
import { ALL } from "../home/folderView";
import styles from "./MeetingsFolderRow.module.css";
import type { SettingSaver } from "./useSettingSaver";

export interface MeetingsFolderRowProps {
  /** The meetings folder setting: an absolute path. */
  folder: SettingSaver<string>;
  /** The line under the label; by default, what a change does. */
  description?: string;
}

/**
 * The folder meetings are saved in, and a button that picks another with the
 * system's folder picker. The meetings already saved stay where they are:
 * Mneme then lists the meetings in the new folder, and saves new ones there.
 */
export function MeetingsFolderRow({
  folder,
  description = "Where Mneme keeps your meetings. Changing it moves nothing.",
}: MeetingsFolderRowProps) {
  const labelId = useId();
  const library = useLibrary();
  const [picking, setPicking] = useState(false);
  const [pickError, setPickError] = useState<string | null>(null);

  async function choose() {
    setPicking(true);
    setPickError(null);
    try {
      const path = await api.chooseMeetingsFolder();
      if (path === null || path === folder.value) return;
      if (await folder.save(path)) {
        // Another folder has other meetings and folders.
        library.setView(ALL);
        library.data.reload();
      }
    } catch (failure) {
      setPickError(errorMessage(failure));
    } finally {
      setPicking(false);
    }
  }

  const error = folder.error ?? pickError;

  return (
    <GroupRow
      label="Save meetings in"
      labelId={labelId}
      description={description}
      below={
        <>
          <div className={`${styles.path} selectable`} title={folder.value}>
            {folder.value}
          </div>
          {error !== null && (
            <InlineError
              className={styles.message}
              message={`Could not change the folder: ${error}`}
            />
          )}
        </>
      }
    >
      <Button
        size="small"
        aria-describedby={labelId}
        disabled={picking || folder.saving}
        onClick={() => void choose()}
      >
        Choose Folder…
      </Button>
    </GroupRow>
  );
}
