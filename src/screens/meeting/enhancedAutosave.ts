// One `Autosave` per meeting whose enhanced notes have been edited in this
// session, kept for the same reason as the notes' (see notesAutosave.ts): a
// save that is still running or being retried outlives the view.

import { api } from "../../lib/api";
import { Autosave } from "../../lib/autosave";

const savers = new Map<string, Autosave>();

/**
 * The autosave for a meeting's enhanced notes. `loadedText` is what
 * `api.getEnhancedNotes` just returned; an earlier autosave that still holds
 * newer text is returned instead, with that text in `text`.
 */
export function enhancedAutosave(
  meetingId: string,
  loadedText: string,
): Autosave {
  const existing = savers.get(meetingId);
  if (existing !== undefined && !existing.isSettled) return existing;

  for (const [id, saver] of savers) {
    if (saver.isSettled) savers.delete(id);
  }
  const saver = new Autosave({
    initial: loadedText,
    save: (text) => api.saveEnhancedNotes(meetingId, text),
  });
  savers.set(meetingId, saver);
  return saver;
}

/**
 * Before the enhanced notes are written again: saves what was typed in them,
 * then forgets the autosave, so the old text is not saved over the new.
 * Resolves to why the edits could not be saved, or null.
 */
export async function settleEnhancedEdits(
  meetingId: string,
): Promise<string | null> {
  const saver = savers.get(meetingId);
  if (saver === undefined) return null;
  await saver.flush();
  const status = saver.status;
  if (status.state === "failed") return status.message;
  saver.dispose();
  savers.delete(meetingId);
  return null;
}

/** Drops every autosave and its timers, unsaved text included. For tests only. */
export function resetEnhancedAutosave(): void {
  for (const saver of savers.values()) saver.dispose();
  savers.clear();
}
