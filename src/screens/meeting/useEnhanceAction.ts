import { useState } from "react";
import { api } from "../../lib/api";
import { errorMessage } from "../../lib/errors";
import {
  hostNeedingApproval,
  NEEDS_HOST_APPROVAL,
  NEEDS_REPLACE_CONFIRM,
} from "../../lib/notesSource";
import { useModelLibrary } from "../../state/modelLibrary";
import { settleEnhancedEdits } from "./enhancedAutosave";

/** A question to ask before an enhancement can start. */
export type EnhanceQuestion =
  /** No source is set up: say so, and offer Settings. */
  | { kind: "noSource" }
  /** The server's host has not been approved yet. */
  | { kind: "host"; host: string; replaceEdited: boolean }
  /** The enhanced notes were edited, and would be replaced. */
  | { kind: "replace" };

export interface EnhanceAction {
  /** Asks for an enhancement of the meeting. */
  enhance: (replaceEdited?: boolean) => Promise<void>;
  /** A request is being answered. */
  busy: boolean;
  /** Why the last request was refused, or null. */
  error: string | null;
  /** The question waiting for an answer, or null. */
  question: EnhanceQuestion | null;
  /** Approves the host the question names, then asks again. Rejects with why it could not. */
  approveHost: () => Promise<void>;
  /** Asks again, replacing the edited enhanced notes. */
  replace: () => Promise<void>;
  dismiss: () => void;
}

/**
 * What pressing Enhance notes does. It starts the run, or answers with a
 * question first (no source, a host to approve, edits to replace) or with
 * the reason it was refused. The run itself is followed by `useEnhance`.
 */
export function useEnhanceAction(meetingId: string): EnhanceAction {
  const { settings } = useModelLibrary();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [question, setQuestion] = useState<EnhanceQuestion | null>(null);
  // Settings that have not been read (or from a backend without the field)
  // say nothing; the backend's refusal does.
  const source = settings?.notesSource;

  async function enhance(replaceEdited = false) {
    setError(null);
    if (source === null) {
      setQuestion({ kind: "noSource" });
      return;
    }
    setBusy(true);
    try {
      // What was typed in the enhanced notes is saved first, so the backend
      // knows they were edited and nothing old is saved over the new ones.
      const unsaved = await settleEnhancedEdits(meetingId);
      if (unsaved !== null) {
        setError(
          `Your changes to the enhanced notes are not saved yet, so they were kept: ${unsaved}`,
        );
        return;
      }
      await api.enhanceMeeting(meetingId, replaceEdited);
    } catch (failure) {
      const message = errorMessage(failure);
      if (message === NEEDS_HOST_APPROVAL) {
        setQuestion({
          kind: "host",
          host: hostNeedingApproval(source ?? null) ?? "the server",
          replaceEdited,
        });
      } else if (message === NEEDS_REPLACE_CONFIRM) {
        setQuestion({ kind: "replace" });
      } else {
        setError(message);
      }
    } finally {
      setBusy(false);
    }
  }

  return {
    enhance,
    busy,
    error,
    question,
    approveHost: async () => {
      if (question?.kind !== "host") return;
      await api.approveHost(question.host);
      setQuestion(null);
      await enhance(question.replaceEdited);
    },
    replace: async () => {
      setQuestion(null);
      await enhance(true);
    },
    dismiss: () => setQuestion(null),
  };
}
