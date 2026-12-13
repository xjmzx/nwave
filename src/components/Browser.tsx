import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { ArrowUp, FileAudio, Folder, FolderOpen } from "lucide-react";
import { listDir, type Entry, type Slot } from "../lib/tauri";
import { fmtSize } from "../lib/format";
import { cn } from "../lib/cn";

const ROOT_KEY = "nwave.root";
const DIR_KEY = "nwave.dir";

/** What the file picker offers. Keep in step with AUDIO_EXTS in lib.rs. */
const AUDIO_EXTS = ["flac", "mp3", "m4a", "aac", "wav", "ogg", "aiff", "aif"];
/** Both cases: the Linux pickers match `*.wav` literally and would hide `.WAV`. */
const PICKER_EXTS = AUDIO_EXTS.flatMap((e) => [e, e.toUpperCase()]);

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function write(key: string, v: string) {
  try {
    localStorage.setItem(key, v);
  } catch {
    /* storage unavailable: the choice just isn't remembered */
  }
}

interface Props {
  /** Paths loaded in A and B, to mark their rows. */
  loaded: [string | null, string | null];
  onOpen: (slot: Slot, path: string) => void;
}

/** A plain folder browser: pick a root, walk down, click a file to audition
    it — or open a file directly, which brings its folder with it. The full
    library browser (coverage, clip/source views) is nsmpl's and comes over
    later. */
export function Browser({ loaded, onOpen }: Props) {
  const [root, setRoot] = useState<string | null>(() => read(ROOT_KEY));
  const [dir, setDir] = useState<string | null>(() => read(DIR_KEY) ?? read(ROOT_KEY));
  const [entries, setEntries] = useState<Entry[]>([]);
  const [error, setError] = useState<string | null>(null);
  /** Where a click on a file, or Open file, puts it. */
  const [target, setTarget] = useState<Slot>(0);
  const other: Slot = target ? 0 : 1;

  useEffect(() => {
    if (!dir) return;
    let stale = false;
    listDir(dir)
      .then((e) => {
        if (stale) return;
        setEntries(e);
        setError(null);
        write(DIR_KEY, dir);
      })
      .catch((e) => {
        if (stale) return;
        setEntries([]);
        setError(String(e));
      });
    return () => {
      stale = true;
    };
  }, [dir]);

  async function chooseRoot() {
    const picked = await open({
      directory: true,
      title: "Choose a folder of samples",
      defaultPath: root ?? undefined,
    });
    if (typeof picked !== "string") return;
    write(ROOT_KEY, picked);
    setRoot(picked);
    setDir(picked);
  }

  // The folder picker greys out files on macOS, so a file has its own.
  async function chooseFile() {
    const picked = await open({
      title: "Open an audio file",
      filters: [{ name: "Audio", extensions: PICKER_EXTS }],
      defaultPath: dir ?? undefined,
    });
    if (typeof picked !== "string") return;
    const folder = picked.replace(/\/[^/]+$/, "") || "/";
    // Keep the chosen root when the file is inside it; otherwise move there.
    if (!root || (folder !== root && !folder.startsWith(`${root.replace(/\/$/, "")}/`))) {
      write(ROOT_KEY, folder);
      setRoot(folder);
    }
    setDir(folder);
    onOpen(target, picked);
  }

  const atRoot = !dir || !root || dir === root || !dir.startsWith(root);
  const rel = dir && root && dir.startsWith(root) ? dir.slice(root.length) : "";

  return (
    <div className="flex h-full min-h-0 flex-col rounded-lg bg-panel">
      <div className="flex items-center gap-1 p-2">
        <button
          onClick={chooseRoot}
          title={root ?? "Choose a folder"}
          className="flex min-w-0 flex-1 items-center gap-2 rounded px-2 py-1 text-left text-sm hover:bg-surfaceHover"
        >
          <FolderOpen size={14} className="shrink-0 text-muted" />
          <span className="truncate">
            {root ? root.split("/").filter(Boolean).pop() : "Choose a folder…"}
          </span>
        </button>
        <button
          onClick={chooseFile}
          title={`Open file… (into ${"AB"[target]})`}
          aria-label="Open file"
          className="rounded p-1.5 text-muted hover:bg-surfaceHover hover:text-fg"
        >
          <FileAudio size={14} />
        </button>
        <button
          onClick={() => dir && setDir(dir.replace(/\/[^/]+\/?$/, "") || "/")}
          disabled={atRoot}
          title="Up one folder"
          className="rounded p-1.5 text-muted hover:bg-surfaceHover hover:text-fg disabled:opacity-30 disabled:hover:bg-transparent"
        >
          <ArrowUp size={14} />
        </button>
      </div>
      <div className="flex items-center gap-1 px-4 pb-2 text-xs text-muted">
        <span className="mr-1">Load into</span>
        {([0, 1] as const).map((slot) => (
          <button
            key={slot}
            onClick={() => setTarget(slot)}
            aria-pressed={target === slot}
            aria-label={`Load into ${"AB"[slot]}`}
            title={`Click a file to load it into ${"AB"[slot]}; the other one stays as it is`}
            className={cn(
              "h-6 w-7 rounded font-semibold",
              target === slot ? "bg-fg text-bg" : "bg-surface hover:bg-surfaceHover hover:text-fg",
            )}
          >
            {"AB"[slot]}
          </button>
        ))}
      </div>
      {rel && <div className="truncate px-4 pb-1 text-xs text-muted">{rel}</div>}
      {error && <div className="px-4 py-2 text-xs text-alert">{error}</div>}

      <ul className="min-h-0 flex-1 overflow-auto text-sm">
        {entries.map((e) => {
          const slot = (["A", "B"] as const).filter((_, i) => loaded[i] === e.path).join("");
          return (
            <li
              key={e.path}
              className={cn(
                "group flex items-center gap-2 px-3 py-1 hover:bg-surfaceHover",
                slot && "bg-surface",
              )}
            >
              <button
                onClick={() => (e.is_dir ? setDir(e.path) : onOpen(target, e.path))}
                className="flex min-w-0 flex-1 items-center gap-2 text-left"
                title={e.name}
              >
                {e.is_dir ? (
                  <Folder size={13} className="w-4 shrink-0 text-muted" />
                ) : (
                  <span className="w-4 shrink-0 text-center text-xs font-semibold text-accent">
                    {slot}
                  </span>
                )}
                <span className={cn("truncate", e.is_dir && "text-muted")}>{e.name}</span>
              </button>
              {!e.is_dir && (
                <>
                  <span className="shrink-0 text-xs tabular-nums text-muted group-hover:hidden">
                    {fmtSize(e.size)}
                  </span>
                  <button
                    onClick={() => onOpen(other, e.path)}
                    title={`Load into ${"AB"[other]} instead`}
                    className="hidden shrink-0 rounded px-1.5 text-xs text-muted hover:bg-surface hover:text-fg group-hover:block"
                  >
                    {"AB"[other]}
                  </button>
                </>
              )}
            </li>
          );
        })}
        {dir && !error && entries.length === 0 && (
          <li className="px-4 py-2 text-xs text-muted">No folders or audio files here.</li>
        )}
      </ul>
    </div>
  );
}
