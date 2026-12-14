import { useEffect, useRef, useState } from "react";
import { Check, Copy, KeyRound, Trash2 } from "lucide-react";
import { keyClear, keyShow, keyStore, type KeyInfo } from "../lib/tauri";
import { cn } from "../lib/cn";

const short = (npub: string) => `${npub.slice(0, 12)}…${npub.slice(-8)}`;

/** The signing key: whether there is one, and a small panel to paste or remove
    it. A keychain that cannot be read shows as that, never as "no key", and
    nothing can be stored until it can be read. */
export function KeyButton({ className }: { className: string }) {
  const [open, setOpen] = useState(false);
  const [info, setInfo] = useState<KeyInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [secret, setSecret] = useState("");
  /** Just stored: say that it was read back. */
  const [stored, setStored] = useState(false);
  const [removing, setRemoving] = useState(false);
  const [copied, setCopied] = useState(false);
  const box = useRef<HTMLDivElement>(null);

  const run = async (call: Promise<KeyInfo>) => {
    setBusy(true);
    setError(null);
    try {
      setInfo(await call);
      return true;
    } catch (e) {
      setError(String(e));
      return false;
    } finally {
      setBusy(false);
    }
  };

  useEffect(() => {
    run(keyShow());
  }, []);

  const close = () => {
    setOpen(false);
    setSecret("");
    setStored(false);
    setRemoving(false);
    setCopied(false);
    // Keep "cannot read", which still holds; drop a mistyped key's message.
    if (info) setError(null);
  };
  const closeRef = useRef(close);
  closeRef.current = close;
  useEffect(() => {
    if (!open) return;
    const away = (e: PointerEvent) => {
      if (!box.current?.contains(e.target as Node)) closeRef.current();
    };
    window.addEventListener("pointerdown", away);
    return () => window.removeEventListener("pointerdown", away);
  }, [open]);

  const store = async () => {
    if (!secret.trim() || busy) return;
    if (await run(keyStore(secret))) {
      setSecret("");
      setStored(true);
    }
  };

  const remove = async () => {
    if (await run(keyClear())) setStored(false);
    setRemoving(false);
  };

  const copy = () => {
    navigator.clipboard
      .writeText(info?.npub ?? "")
      .then(() => setCopied(true))
      .catch((e) => setError(String(e)));
  };

  const npub = info?.npub;
  const action =
    "rounded bg-surface px-3 py-1.5 text-fg hover:bg-surfaceHover disabled:opacity-30 disabled:hover:bg-surface";

  return (
    <div
      ref={box}
      className="relative mt-auto"
      // Space, Tab and the rest belong to the panel here, not the player.
      onKeyDown={(e) => {
        if (!open) return;
        e.stopPropagation();
        if (e.key === "Escape") close();
      }}
    >
      <button
        className={cn(className, !npub && "text-muted")}
        onClick={() => (open ? close() : setOpen(true))}
        aria-label="Signing key"
        aria-expanded={open}
        title={npub ? `Signing key: ${short(npub)}` : info ? "No signing key stored" : (error ?? "Signing key")}
      >
        <KeyRound size={15} />
      </button>

      {open && (
        <div
          role="dialog"
          aria-label="Signing key"
          className="absolute bottom-0 right-full z-10 mr-3 w-80 space-y-3 rounded-lg bg-panel p-4 text-xs text-fg shadow-lg ring-1 ring-surfaceHover"
        >
          <div className="flex items-baseline gap-2">
            <span className="text-sm font-semibold">Signing key</span>
            {info?.dev && (
              <span className="text-warn" title="This build keeps its own key, apart from the installed app's">
                dev build
              </span>
            )}
          </div>

          {npub ? (
            <>
              <div className="flex items-center gap-2 font-mono">
                <span className="truncate" title={npub}>{short(npub)}</span>
                <button onClick={copy} title="Copy the public key" aria-label="Copy the public key" className="rounded p-1 text-muted hover:text-fg">
                  {copied ? <Check size={12} /> : <Copy size={12} />}
                </button>
                <button
                  onClick={() => setRemoving(true)}
                  disabled={busy}
                  title="Remove from the keychain…"
                  aria-label="Remove from the keychain"
                  className="ml-auto rounded p-1 text-muted hover:text-alert"
                >
                  <Trash2 size={12} />
                </button>
              </div>
              {removing ? (
                <div className="space-y-2">
                  <p>Remove this key from the keychain? nwave cannot show it again, so be sure you have it elsewhere.</p>
                  <div className="flex gap-2">
                    <button className={cn(action, "text-alert")} onClick={remove} disabled={busy}>Remove</button>
                    <button className={action} onClick={() => setRemoving(false)}>Keep</button>
                  </div>
                </div>
              ) : (
                <p className="flex items-center gap-1.5 text-muted">
                  <Check size={12} className="shrink-0" />
                  {stored ? "Stored, and read back from the keychain to check." : "Stored in the system keychain."}
                </p>
              )}
            </>
          ) : info ? (
            <form
              className="space-y-3"
              onSubmit={(e) => {
                e.preventDefault();
                store();
              }}
            >
              <input
                type="password"
                autoFocus
                value={secret}
                onChange={(e) => setSecret(e.target.value)}
                placeholder="Paste an nsec"
                aria-label="Secret key"
                autoComplete="off"
                spellCheck={false}
                className="w-full rounded bg-surface px-2.5 py-1.5 font-mono outline-none placeholder:text-muted focus:ring-1 focus:ring-muted"
              />
              <div className="flex items-center gap-3">
                <button type="submit" className={action} disabled={!secret.trim() || busy}>Store</button>
                <span className="text-muted">Kept in the system keychain.</span>
              </div>
            </form>
          ) : (
            <button className={action} onClick={() => run(keyShow())} disabled={busy}>Try again</button>
          )}

          {error && <p className="break-words text-alert first-letter:uppercase">{error}</p>}
        </div>
      )}
    </div>
  );
}
