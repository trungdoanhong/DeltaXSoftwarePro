// The first thing a browser at the remote door shows: type the code shown at the app.
// Nothing of the cell is reachable before.
// OWNER: ui-access.
import { useEffect, useState } from "react";
import { IconBackspace, IconDeviceMobile, IconRobot } from "@tabler/icons-react";
import { remoteSession } from "../../api";
import { hasCode, toApiError } from "../../api/errors";
import { setLanguage, t } from "../../i18n";
import { ui } from "../../store/ui";
import { access } from "./accessStore";
import { CODE_DIGITS, pressPadKey, type PadKey } from "./model";
import { startPaired } from "./start";
import "./access.css";

/** What this device is, as a first name for it. */
export function guessDeviceName(userAgent: string): string {
  if (/iPhone/.test(userAgent)) return "iPhone";
  if (/iPad/.test(userAgent)) return "iPad";
  if (/Android/.test(userAgent)) return /Mobile/.test(userAgent) ? "Android phone" : "Android tablet";
  if (/Macintosh|Mac OS X/.test(userAgent)) return "Mac";
  if (/Windows/.test(userAgent)) return "Windows PC";
  if (/Linux/.test(userAgent)) return "Linux PC";
  return "Browser";
}

const PAD_ROWS: PadKey[][] = [
  ["1", "2", "3"],
  ["4", "5", "6"],
  ["7", "8", "9"],
  ["clear", "0", "back"],
];

/** A touch screen with no keyboard of its own (an operator panel, a tablet) types with the pad. */
function NumberPad({ disabled, onKey }: { disabled: boolean; onKey: (key: PadKey) => void }) {
  return (
    <div className="acc-pad" role="group" aria-label={t("access.pair.keypad")}>
      {PAD_ROWS.flat().map((key) => (
        <button
          key={key}
          type="button"
          className={`btn acc-pad-key${key === "clear" || key === "back" ? " acc-pad-edit" : ""}`}
          disabled={disabled}
          aria-label={key === "back" ? t("access.pair.back") : undefined}
          title={key === "back" ? t("access.pair.back") : undefined}
          onClick={() => onKey(key)}
        >
          {key === "back" ? <IconBackspace size={22} aria-hidden /> : key === "clear" ? t("access.pair.clear") : key}
        </button>
      ))}
    </div>
  );
}

export function PairScreen() {
  const [code, setCode] = useState("");
  const [name, setName] = useState(() => guessDeviceName(navigator.userAgent));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // The settings are not loaded yet: follow the browser's language.
  const [, setReady] = useState(false);
  useEffect(() => {
    setLanguage(navigator.language.toLowerCase().startsWith("vi") ? "vi" : "en");
    setReady(true);
  }, []);

  // A phone's own keyboard would cover the pad: the code field takes focus only with a mouse.
  const [focusCode] = useState(() => !window.matchMedia?.("(pointer: coarse)").matches);

  const pair = async () => {
    if (busy || code.length !== CODE_DIGITS || !remoteSession) return;
    setBusy(true);
    setError(null);
    try {
      access.set(await remoteSession.pair(code, name));
      await startPaired();
    } catch (e) {
      setCode("");
      if (hasCode(e, "permissionDenied")) setError(t("access.pair.wrong"));
      else if (hasCode(e, "busy") || hasCode(e, "invalidArgument")) setError(toApiError(e).message);
      else ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="acc-pair">
      <form
        className="acc-pair-card"
        onSubmit={(e) => {
          e.preventDefault();
          void pair();
        }}
      >
        <div className="acc-pair-brand">
          <IconRobot size={24} aria-hidden />
          <span>Delta X Software Pro</span>
        </div>
        <h1 className="acc-pair-title">{t("access.pair.title")}</h1>
        <p className="acc-pair-text">{t("access.pair.body")}</p>
        <label className="acc-label" htmlFor="acc-pair-code">
          {t("access.pair.code")}
        </label>
        <input
          id="acc-pair-code"
          // The number pad below types the code: no second keyboard over it.
          data-osk="off"
          className="acc-code-input"
          inputMode="numeric"
          autoComplete="one-time-code"
          autoFocus={focusCode}
          maxLength={CODE_DIGITS}
          placeholder="000000"
          value={code}
          disabled={busy}
          aria-invalid={error !== null}
          aria-describedby={error ? "acc-pair-error" : undefined}
          onChange={(e) => {
            setCode(e.target.value.replace(/\D/g, "").slice(0, CODE_DIGITS));
            setError(null);
          }}
        />
        <NumberPad
          disabled={busy}
          onKey={(key) => {
            setCode((now) => pressPadKey(now, key));
            setError(null);
          }}
        />
        {error && (
          <div className="ws-field-error" id="acc-pair-error" role="alert">
            {error}
          </div>
        )}
        <label className="acc-label" htmlFor="acc-pair-name">
          {t("access.pair.name")}
        </label>
        <div className="acc-name">
          <IconDeviceMobile size={16} aria-hidden />
          <input
            id="acc-pair-name"
            className="input"
            autoComplete="off"
            maxLength={40}
            value={name}
            disabled={busy}
            onChange={(e) => setName(e.target.value)}
          />
        </div>
        <button type="submit" className="btn primary acc-pair-go" disabled={busy || code.length !== CODE_DIGITS}>
          {t(busy ? "access.pair.pairing" : "access.pair.go")}
        </button>
        <p className="acc-pair-hint">{t("access.pair.hint")}</p>
      </form>
    </div>
  );
}
