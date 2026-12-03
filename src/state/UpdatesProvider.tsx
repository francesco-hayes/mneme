import {
  type ReactNode,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from "react";
import { api, type UpdateStatus } from "../lib/api";
import { errorMessage } from "../lib/errors";
import { type Updates, UpdatesContext } from "./updates";

/**
 * Keeps the update status from the backend for the whole app: what the last
 * check found, and whether the user answered the question about checking.
 * Asks nobody on its own; the backend checks only when the user said so.
 */
export function UpdatesProvider({ children }: { children: ReactNode }) {
  const [status, setStatus] = useState<UpdateStatus | null>(null);
  const [checking, setChecking] = useState(false);
  const [checkError, setCheckError] = useState<string | null>(null);
  const [laterVersion, setLaterVersion] = useState<string | null>(null);

  useEffect(() => {
    let mounted = true;
    let sawEvent = false;
    const unsubscribe = api.onUpdateStatus((next) => {
      sawEvent = true;
      setStatus(next);
    });
    api.getUpdateStatus().then(
      (first) => {
        // An event that arrived while this call was in flight is newer.
        if (mounted && !sawEvent) setStatus(first);
      },
      (error: unknown) => {
        // Nothing to offer then; Check now in Settings still works.
        console.error("Could not read the update status", error);
      },
    );
    return () => {
      mounted = false;
      unsubscribe();
    };
  }, []);

  const check = useCallback(async () => {
    setChecking(true);
    setCheckError(null);
    try {
      setStatus(await api.checkForUpdates());
    } catch (error) {
      setCheckError(errorMessage(error));
    } finally {
      setChecking(false);
    }
  }, []);

  const openPage = useCallback(
    (version: string) => api.openUpdatePage(version),
    [],
  );
  const install = useCallback(
    (version: string) => api.installUpdate(version),
    [],
  );
  const restart = useCallback(() => api.restartToUpdate(), []);

  const value = useMemo<Updates>(
    () => ({
      status,
      checking,
      checkError,
      check,
      openPage,
      install,
      restart,
      laterVersion,
      later: setLaterVersion,
    }),
    [
      status,
      checking,
      checkError,
      check,
      openPage,
      install,
      restart,
      laterVersion,
    ],
  );

  return <UpdatesContext value={value}>{children}</UpdatesContext>;
}
