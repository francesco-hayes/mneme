// The rules about where enhanced notes are made that do not depend on React
// or on the backend: what kind of host a server URL names, and the sentences
// that say where notes go and where they were made. Settings, the meeting
// view and the mock use them, so all three say the same thing.

import type { EnhancedNotes, NotesSource } from "./api/types";

/** What `enhanceMeeting` rejects with when the server's host has not been approved. */
export const NEEDS_HOST_APPROVAL = "needsHostApproval";
/** What `enhanceMeeting` rejects with when the enhanced notes were edited and `replaceEdited` was not passed. */
export const NEEDS_REPLACE_CONFIRM = "needsReplaceConfirm";

/**
 * Where a host is: this Mac (`localhost`, `127.0.0.1`, `::1`), the local
 * network (`10.*`, `172.16–31.*`, `192.168.*`, `*.local`), or anywhere else.
 */
export type HostKind = "loopback" | "private" | "remote";

/** The parts of a server URL that matter here, or null when it is not an http(s) URL. */
export function parseServerUrl(
  baseUrl: string,
): { host: string; hostname: string; https: boolean } | null {
  let url: URL;
  try {
    url = new URL(baseUrl.trim());
  } catch {
    return null;
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") return null;
  if (url.hostname === "") return null;
  return {
    host: url.host,
    hostname: url.hostname.replace(/^\[|\]$/g, "").toLowerCase(),
    https: url.protocol === "https:",
  };
}

/**
 * The host a server URL sends to, as it is approved and shown:
 * `localhost:1234`, `api.example.com`. Null for a URL that cannot be read.
 */
export function serverHost(baseUrl: string): string | null {
  return parseServerUrl(baseUrl)?.host ?? null;
}

export function hostKind(hostname: string): HostKind {
  const name = hostname.replace(/^\[|\]$/g, "").toLowerCase();
  if (name === "localhost" || name === "::1" || /^127\./.test(name)) {
    return "loopback";
  }
  if (
    /^10\./.test(name) ||
    /^192\.168\./.test(name) ||
    /^172\.(1[6-9]|2\d|3[01])\./.test(name) ||
    name.endsWith(".local")
  ) {
    return "private";
  }
  return "remote";
}

/**
 * Why a server URL cannot be used, or null when it can. HTTPS is required
 * except on this Mac and the local network.
 */
export function serverUrlProblem(baseUrl: string): string | null {
  if (baseUrl.trim() === "") return "Enter the server's address.";
  const parsed = parseServerUrl(baseUrl);
  if (parsed === null) {
    return "Enter an address that starts with http:// or https://.";
  }
  if (!parsed.https && hostKind(parsed.hostname) === "remote") {
    return `Use https:// for ${parsed.host}: plain http is only allowed on this Mac and your local network.`;
  }
  return null;
}

/**
 * The host a source sends meetings to that needs the user's yes first, or
 * null when it sends nowhere off this Mac.
 */
export function hostNeedingApproval(source: NotesSource | null): string | null {
  if (source?.kind !== "server") return null;
  const parsed = parseServerUrl(source.baseUrl);
  if (parsed === null || hostKind(parsed.hostname) === "loopback") return null;
  return parsed.host;
}

/**
 * Where the saved source sends notes, in one line: `Stays on this Mac`,
 * `Stays on this Mac (localhost:1234)`, `Sent to studio.local:1234 on your
 * local network`, `Sent to api.example.com`.
 */
export function whereNotesGo(source: NotesSource | null): string {
  if (source === null) return "Nowhere: no notes model is set up.";
  if (source.kind !== "server") return "Stays on this Mac";
  const parsed = parseServerUrl(source.baseUrl);
  if (parsed === null) return `Sent to ${source.baseUrl}`;
  switch (hostKind(parsed.hostname)) {
    case "loopback":
      return `Stays on this Mac (${parsed.host})`;
    case "private":
      return `Sent to ${parsed.host} on your local network`;
    case "remote":
      return `Sent to ${parsed.host}`;
  }
}

/**
 * Where enhanced notes were made, for the line under them: `Enhanced on this
 * Mac with Qwen3.5 4B`, `Enhanced by api.example.com with model-name`.
 */
export function whereItRan(notes: Pick<EnhancedNotes, "ranOn" | "model">) {
  return notes.ranOn === "this-mac"
    ? `Enhanced on this Mac with ${notes.model}`
    : `Enhanced by ${notes.ranOn} with ${notes.model}`;
}
