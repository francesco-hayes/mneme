import { useState } from "react";
import { ConfirmDialog } from "../../components";
import { errorMessage } from "../../lib/errors";
import { useNavigation } from "../../state/navigation";
import type { EnhanceAction } from "./useEnhanceAction";

/**
 * The questions Enhance notes can ask before it starts: that a notes model is
 * needed (and where to set one up), whether a meeting may go to a server's
 * host, and whether edited enhanced notes may be replaced.
 */
export function EnhanceQuestions({ action }: { action: EnhanceAction }) {
  const { navigate } = useNavigation();
  const [approving, setApproving] = useState(false);
  const [approveError, setApproveError] = useState<string | null>(null);
  const { question } = action;
  if (question === null) return null;

  switch (question.kind) {
    case "noSource":
      return (
        <ConfirmDialog
          title="Enhance notes needs a notes model"
          message="Choose where it runs in Settings: a model from Mneme's list, a model file already on this Mac, or a server you name."
          confirmLabel="Open Settings"
          onConfirm={() => {
            action.dismiss();
            navigate({ name: "settings", section: "notes-model" });
          }}
          onCancel={action.dismiss}
        />
      );
    case "host":
      return (
        <ConfirmDialog
          title={`Send this meeting to ${question.host}?`}
          message={`To enhance the notes, Mneme sends this meeting's notes, transcript, title and date to ${question.host}. You are asked once for each server.`}
          confirmLabel="Send"
          busyLabel="Sending…"
          busy={approving}
          error={approveError}
          onConfirm={() => {
            setApproving(true);
            setApproveError(null);
            action.approveHost().then(
              () => setApproving(false),
              (failure: unknown) => {
                setApproving(false);
                setApproveError(
                  `Could not remember the server: ${errorMessage(failure)}`,
                );
              },
            );
          }}
          onCancel={() => {
            setApproveError(null);
            action.dismiss();
          }}
        />
      );
    case "replace":
      return (
        <ConfirmDialog
          title="Replace your edited enhanced notes?"
          message="You changed the enhanced notes of this meeting. Enhancing again writes new ones in their place. Your own notes stay as they are."
          confirmLabel="Replace"
          danger
          onConfirm={() => void action.replace()}
          onCancel={action.dismiss}
        />
      );
  }
}
