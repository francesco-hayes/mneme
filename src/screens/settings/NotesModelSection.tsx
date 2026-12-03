import { useEffect, useId, useRef, useState } from "react";
import {
  Button,
  ConfirmDialog,
  Group,
  GroupRow,
  InlineError,
  ModelList,
  ModelRow,
  Section,
  WarningIcon,
} from "../../components";
import {
  api,
  type ModelFileInfo,
  type NotesModelInfo,
  type NotesSource,
} from "../../lib/api";
import { errorMessage } from "../../lib/errors";
import { formatBytes } from "../../lib/format";
import {
  hostKind,
  parseServerUrl,
  serverUrlProblem,
  whereNotesGo,
} from "../../lib/notesSource";
import { useLoad } from "../../lib/useLoad";
import { useModelLibrary } from "../../state/modelLibrary";
import styles from "./NotesModelSection.module.css";
import type { SettingSaver } from "./useSettingSaver";

type SourceKind = NotesSource["kind"];

const loadNotesModels = () => api.listNotesModels();

export interface NotesModelSectionProps {
  /** The saved source, or null when none is set up. */
  source: NotesSource | null;
  autoEnhance: SettingSaver<boolean>;
  /** Scrolled to and explained, when Enhance notes sent the user here. */
  focus?: boolean;
}

/**
 * Where enhanced notes are made: a model from Mneme's list, a model file
 * already on this Mac, or a server the user names. Choosing Mneme's list
 * saves it at once; a model file is saved once picked, and a server once its
 * fields are filled in and saved. Under the choice, where it sends a
 * meeting's notes to be enhanced. Then, in a section of its own, whether enhancing starts by
 * itself after each meeting.
 */
export function NotesModelSection({
  source,
  autoEnhance,
  focus = false,
}: NotesModelSectionProps) {
  const library = useModelLibrary();
  const [chosen, setChosen] = useState<SourceKind | null>(source?.kind ?? null);
  const [saveError, setSaveError] = useState<string | null>(null);
  const models = useLoad(loadNotesModels);
  const list: readonly NotesModelInfo[] =
    models.status === "ready" ? models.data : [];
  const top = useRef<HTMLDivElement>(null);
  const name = useId();
  const autoLabel = useId();

  useEffect(() => {
    if (focus) top.current?.scrollIntoView?.({ block: "start" });
  }, [focus]);

  // A download of a notes model that ends (done, or cancelled) changes what
  // is installed: read the list again.
  const { downloads } = library;
  const reloadModels = models.reload;
  const downloading = list
    .filter((model) => downloads.has(model.id))
    .map((model) => model.id)
    .join(" ");
  const before = useRef(downloading);
  useEffect(() => {
    if (before.current !== downloading) reloadModels();
    before.current = downloading;
  }, [downloading, reloadModels]);

  async function save(next: NotesSource): Promise<boolean> {
    setSaveError(null);
    try {
      await library.updateSettings({ notesSource: next });
      return true;
    } catch (failure) {
      setSaveError(errorMessage(failure));
      return false;
    }
  }

  function choose(kind: SourceKind) {
    setChosen(kind);
    setSaveError(null);
    // Mneme's list needs nothing more: it is the choice at once.
    if (kind === "list" && source?.kind !== "list" && list.length > 0) {
      void save({ kind: "list", modelId: list[0].id });
    }
  }

  const options: { kind: SourceKind; label: string; description: string }[] = [
    {
      kind: "list",
      label: "Mneme's list",
      description: "A model Mneme downloads and runs on this Mac.",
    },
    {
      kind: "file",
      label: "Model file",
      description:
        "A .gguf file already on this Mac, such as one LM Studio downloaded.",
    },
    {
      kind: "server",
      label: "Server",
      description:
        "LM Studio, Ollama or another server you choose, here or elsewhere.",
    },
  ];

  return (
    <>
      <div ref={top} className={styles.anchor}>
        <Section
          title="Notes model"
          description="Turns a meeting's notes and transcript into enhanced notes."
        >
          {focus && source === null && (
            <p className={styles.callout}>
              Enhance notes needs a notes model. Choose where it runs.
            </p>
          )}
          <Group role="radiogroup" aria-label="Where the notes model runs">
            {options.map((option) => (
              <div key={option.kind} className={styles.option}>
                <label className={styles.optionLine}>
                  <input
                    type="radio"
                    name={name}
                    className={styles.radio}
                    checked={chosen === option.kind}
                    disabled={option.kind === "list" && list.length === 0}
                    onChange={() => choose(option.kind)}
                  />
                  <span className={styles.optionText}>
                    <span className={styles.optionLabel}>{option.label}</span>
                    <span className={styles.optionDescription}>
                      {option.description}
                    </span>
                  </span>
                </label>
                {chosen === option.kind && (
                  <div className={styles.detail}>
                    {option.kind === "list" && (
                      <ListModels
                        models={list}
                        loadError={
                          models.status === "error" ? models.message : null
                        }
                        onRetry={models.reload}
                        onChanged={models.reload}
                      />
                    )}
                    {option.kind === "file" && (
                      <ModelFile
                        savedPath={source?.kind === "file" ? source.path : null}
                        onPicked={(file) =>
                          save({ kind: "file", path: file.path })
                        }
                      />
                    )}
                    {option.kind === "server" && (
                      <ServerFields
                        saved={source?.kind === "server" ? source : null}
                        save={save}
                      />
                    )}
                  </div>
                )}
              </div>
            ))}
            {saveError !== null && (
              <div className={styles.option}>
                <InlineError
                  message={`Could not change the notes model: ${saveError}`}
                />
              </div>
            )}
          </Group>

          <div className={styles.where}>
            <p>
              <span className={styles.whereLabel}>Enhancing:</span>{" "}
              {whereNotesGo(source)}
            </p>
            {source?.kind === "server" && keepsModelLoaded(source.baseUrl) && (
              <p className={styles.note}>
                Mneme cannot free a server&apos;s memory: LM Studio or Ollama
                may keep the model loaded during meetings, which leaves less
                memory for transcribing.
              </p>
            )}
          </div>
        </Section>
      </div>

      <Section title="Enhanced notes">
        <Group>
          <GroupRow
            label="Enhance notes automatically after each meeting"
            labelId={autoLabel}
            description="Starts when a meeting stops, with the notes model above."
            below={
              autoEnhance.error !== null && (
                <InlineError
                  className={styles.message}
                  message={`Could not change this: ${autoEnhance.error}`}
                />
              )
            }
          >
            <input
              type="checkbox"
              role="switch"
              className={styles.switch}
              aria-labelledby={autoLabel}
              checked={autoEnhance.value}
              onChange={(event) => void autoEnhance.save(event.target.checked)}
            />
          </GroupRow>
        </Group>
      </Section>
    </>
  );
}

/** A server on this Mac shares its memory with Mneme. */
function keepsModelLoaded(baseUrl: string): boolean {
  const parsed = parseServerUrl(baseUrl);
  return parsed !== null && hostKind(parsed.hostname) === "loopback";
}

function ListModels({
  models,
  loadError,
  onRetry,
  onChanged,
}: {
  models: readonly NotesModelInfo[];
  loadError: string | null;
  onRetry: () => void;
  onChanged: () => void;
}) {
  const library = useModelLibrary();
  const [deleting, setDeleting] = useState<NotesModelInfo | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  if (loadError !== null) {
    return (
      <InlineError
        message={`Could not list the notes models: ${loadError}`}
        onRetry={onRetry}
      />
    );
  }

  async function confirmDelete(model: NotesModelInfo) {
    setBusy(true);
    setDeleteError(null);
    try {
      await library.deleteModel(model.id);
      setDeleting(null);
      onChanged();
    } catch (failure) {
      setDeleteError(errorMessage(failure));
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <ModelList aria-label="Notes models">
        {models.map((model) => (
          <ModelRow
            key={model.id}
            model={{ ...model, note: `${model.note} ${model.license}.` }}
            download={library.downloads.get(model.id)}
            onDownload={() => void library.download(model.id)}
            onCancelDownload={() => void library.cancelDownload(model.id)}
            onDismissError={() => library.dismissDownloadError(model.id)}
            installedActions={
              <Button
                size="small"
                variant="plain"
                aria-label={`Delete ${model.name}`}
                onClick={() => {
                  setDeleteError(null);
                  setDeleting(model);
                }}
              >
                Delete
              </Button>
            }
          >
            {model.tooLarge && (
              <p className={styles.warning}>
                <WarningIcon />
                <span>
                  This model may be too large for this Mac&apos;s memory. It can
                  still be used, but enhancing may be slow.
                </span>
              </p>
            )}
          </ModelRow>
        ))}
      </ModelList>
      {deleting !== null && (
        <ConfirmDialog
          title={`Delete ${deleting.name}?`}
          message={`Its ${formatBytes(deleting.sizeBytes)} file is removed from this Mac. You can download it again.`}
          confirmLabel="Delete"
          busyLabel="Deleting…"
          danger
          busy={busy}
          error={deleteError}
          onConfirm={() => void confirmDelete(deleting)}
          onCancel={() => setDeleting(null)}
        />
      )}
    </>
  );
}

function ModelFile({
  savedPath,
  onPicked,
}: {
  savedPath: string | null;
  onPicked: (file: ModelFileInfo) => Promise<boolean>;
}) {
  // What is known about the saved file: read from disk, or just picked.
  const [file, setFile] = useState<
    | { status: "none" }
    | { status: "reading" }
    | { status: "found"; info: ModelFileInfo }
    | { status: "missing"; path: string }
    | { status: "error"; message: string }
  >(savedPath === null ? { status: "none" } : { status: "reading" });
  const [picking, setPicking] = useState(false);
  const [pickError, setPickError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    if (savedPath === null) return;
    let current = true;
    api.getModelFile(savedPath).then(
      (info) => {
        if (!current) return;
        setFile(
          info === null
            ? { status: "missing", path: savedPath }
            : { status: "found", info },
        );
      },
      (failure: unknown) => {
        if (current)
          setFile({ status: "error", message: errorMessage(failure) });
      },
    );
    return () => {
      current = false;
    };
  }, [savedPath, attempt]);

  async function pick() {
    setPicking(true);
    setPickError(null);
    try {
      const info = await api.chooseModelFile();
      if (info !== null && (await onPicked(info))) {
        setFile({ status: "found", info });
      }
    } catch (failure) {
      setPickError(errorMessage(failure));
    } finally {
      setPicking(false);
    }
  }

  return (
    <div className={styles.file}>
      {file.status === "found" && (
        <div className={styles.fileInfo}>
          <div className={styles.fileName}>{file.info.name}</div>
          <div className={`${styles.note} selectable`}>{file.info.path}</div>
          <div className={styles.note}>
            {formatBytes(file.info.sizeBytes)} · context of{" "}
            {file.info.contextTokens.toLocaleString("en-US")} tokens
          </div>
          {file.info.tooLarge && (
            <p className={styles.warning}>
              <WarningIcon />
              <span>
                This file may be too large for this Mac&apos;s memory. It can
                still be used, but enhancing may be slow.
              </span>
            </p>
          )}
        </div>
      )}
      {file.status === "missing" && (
        <p className={styles.warning} role="alert">
          <WarningIcon />
          <span className="selectable">
            Model file not found: {file.path}. It may have been moved or
            deleted. Choose it again.
          </span>
        </p>
      )}
      {file.status === "error" && (
        <InlineError
          message={`Could not read the model file: ${file.message}`}
          onRetry={() => setAttempt((n) => n + 1)}
        />
      )}
      {file.status === "none" && (
        <p className={styles.note}>No file chosen yet.</p>
      )}
      <div>
        <Button size="small" disabled={picking} onClick={() => void pick()}>
          {file.status === "none" ? "Choose File…" : "Choose Another File…"}
        </Button>
      </div>
      {pickError !== null && (
        <InlineError message={`Could not use that file: ${pickError}`} />
      )}
    </div>
  );
}

function ServerFields({
  saved,
  save,
}: {
  saved: Extract<NotesSource, { kind: "server" }> | null;
  save: (source: NotesSource) => Promise<boolean>;
}) {
  // A key saved or removed changes `hasApiKey` in the settings.
  const { load: readSettings } = useModelLibrary();
  const [baseUrl, setBaseUrl] = useState(saved?.baseUrl ?? "");
  const [model, setModel] = useState(saved?.model ?? "");
  const [context, setContext] = useState(
    saved === null ? "" : String(saved.contextTokens),
  );
  const [apiKey, setApiKey] = useState("");
  const [found, setFound] = useState<string[] | null>(null);
  const [testing, setTesting] = useState(false);
  const [testError, setTestError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [keyError, setKeyError] = useState<string | null>(null);
  const [savedNote, setSavedNote] = useState(false);
  const ids = {
    url: useId(),
    model: useId(),
    models: useId(),
    context: useId(),
    contextNote: useId(),
    key: useId(),
  };

  async function test() {
    setTesting(true);
    setTestError(null);
    setFound(null);
    try {
      const { models } = await api.testNotesServer(
        baseUrl.trim(),
        apiKey === "" ? undefined : apiKey,
      );
      setFound(models);
      if (models.length > 0 && !models.includes(model.trim())) {
        setModel(models[0]);
      }
    } catch (failure) {
      setTestError(errorMessage(failure));
    } finally {
      setTesting(false);
    }
  }

  async function submit() {
    setSavedNote(false);
    setKeyError(null);
    const urlProblem = serverUrlProblem(baseUrl);
    const contextTokens = Number(context);
    const next =
      urlProblem ??
      (model.trim() === ""
        ? "Enter the name of the model on the server, or press Test to fill it in."
        : !Number.isInteger(contextTokens) || contextTokens <= 0
          ? "Enter the context size the server runs the model with, in tokens."
          : null);
    setProblem(next);
    if (next !== null) return;

    setSaving(true);
    try {
      const ok = await save({
        kind: "server",
        baseUrl: baseUrl.trim(),
        model: model.trim(),
        contextTokens,
        hasApiKey: saved?.hasApiKey ?? false,
      });
      if (!ok) return;
      if (apiKey !== "") {
        try {
          await api.setNotesServerKey(apiKey);
          setApiKey("");
          await readSettings();
        } catch (failure) {
          setKeyError(errorMessage(failure));
          return;
        }
      }
      setSavedNote(true);
    } finally {
      setSaving(false);
    }
  }

  async function forgetKey() {
    setKeyError(null);
    try {
      await api.setNotesServerKey(null);
      await readSettings();
    } catch (failure) {
      setKeyError(errorMessage(failure));
    }
  }

  return (
    <form
      className={styles.form}
      onSubmit={(event) => {
        event.preventDefault();
        void submit();
      }}
    >
      <label className={styles.fieldLabel} htmlFor={ids.url}>
        Address
      </label>
      <input
        id={ids.url}
        className={styles.field}
        type="url"
        value={baseUrl}
        placeholder="http://localhost:1234/v1"
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => setBaseUrl(event.target.value)}
      />

      <label className={styles.fieldLabel} htmlFor={ids.model}>
        Model
      </label>
      <div className={styles.fieldLine}>
        <input
          id={ids.model}
          className={styles.field}
          value={model}
          list={found !== null ? ids.models : undefined}
          spellCheck={false}
          autoComplete="off"
          onChange={(event) => setModel(event.target.value)}
        />
        <Button
          size="small"
          disabled={testing || baseUrl.trim() === ""}
          onClick={() => void test()}
        >
          {testing ? "Testing…" : "Test"}
        </Button>
        {found !== null && (
          <datalist id={ids.models}>
            {found.map((name) => (
              <option key={name} value={name} />
            ))}
          </datalist>
        )}
      </div>
      {found !== null && (
        <p className={styles.fieldNote} role="status">
          {found.length === 0
            ? "The server answered, but lists no models."
            : `The server answered with ${found.length === 1 ? "1 model" : `${found.length} models`}: ${found.join(", ")}.`}
        </p>
      )}
      {testError !== null && (
        <InlineError
          className={styles.fieldNote}
          message={`Could not reach the server: ${testError}`}
        />
      )}

      <label className={styles.fieldLabel} htmlFor={ids.context}>
        Context size
      </label>
      <div className={styles.fieldLine}>
        <input
          id={ids.context}
          className={`${styles.field} ${styles.short}`}
          inputMode="numeric"
          value={context}
          placeholder="32768"
          aria-describedby={ids.contextNote}
          onChange={(event) => setContext(event.target.value.trim())}
        />
        <span className={styles.unit}>tokens</span>
      </div>
      <p id={ids.contextNote} className={styles.fieldNote}>
        The size the server runs the model with. Some servers cut a long prompt
        without saying so (Ollama does by default), so it must match.
      </p>

      <label className={styles.fieldLabel} htmlFor={ids.key}>
        API key
      </label>
      <div className={styles.fieldLine}>
        <input
          id={ids.key}
          className={styles.field}
          type="password"
          value={apiKey}
          placeholder={saved?.hasApiKey ? "Saved in the Keychain" : "Optional"}
          autoComplete="off"
          onChange={(event) => setApiKey(event.target.value)}
        />
        {saved?.hasApiKey && (
          <Button size="small" variant="plain" onClick={() => void forgetKey()}>
            Remove Key
          </Button>
        )}
      </div>

      <div className={styles.formButtons}>
        {savedNote && (
          <span className={styles.fieldNote} role="status">
            Saved.
          </span>
        )}
        <Button type="submit" size="small" variant="primary" disabled={saving}>
          {saving ? "Saving…" : "Use This Server"}
        </Button>
      </div>
      {problem !== null && <InlineError message={problem} />}
      {keyError !== null && (
        <InlineError message={`Could not save the API key: ${keyError}`} />
      )}
    </form>
  );
}
