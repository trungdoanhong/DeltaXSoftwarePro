// Settings → AI control (MCP): the master switch, the separate "may control devices"
// switch, how an AI client connects, what it can call, and what it did recently.
// OWNER: ui-workspace.
import { useEffect, useState } from "react";
import {
  IconAlertTriangle,
  IconCheck,
  IconChevronRight,
  IconEye,
  IconEyeOff,
  IconLock,
  IconRefresh,
  IconShieldLock,
  IconX,
} from "@tabler/icons-react";
import { api } from "../../api";
import type { McpStatus, McpToolSummary } from "../../api/types";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { Switch } from "../../components/Switch";
import { Dialog } from "../../components/Dialog";
import { clockTime } from "../../components/platform";
import { CommitNumber } from "../../components/NumberField";
import { LIMITS } from "./limits";
import { CopyButton, Group, Row } from "./parts";
import { mcpCommand, mcpInstallPrompt } from "./mcpPrompt";
import { applyMcpStatus } from "./settingsStore";
import { maskSecret, maskToken } from "./validate";

type Confirm = "allowControl" | "regenerate" | null;

export function AiSection() {
  const t = useT();
  const status = useApp((s) => s.mcp);
  const activity = useApp((s) => s.mcpActivity);
  const lang = useApp((s) => s.settings?.language ?? "en");
  const [tools, setTools] = useState<McpToolSummary[] | null>(null);
  const [busy, setBusy] = useState(false);
  const [reveal, setReveal] = useState(false);
  const [confirm, setConfirm] = useState<Confirm>(null);

  useEffect(() => {
    let alive = true;
    api.mcpStatus().then((s) => alive && applyMcpStatus(s), ui.toastError);
    api.mcpTools().then(
      (list) => alive && setTools(list),
      (e) => {
        if (!alive) return;
        setTools([]);
        ui.toastError(e);
      },
    );
    return () => {
      alive = false;
    };
  }, []);

  /** Run one `mcp*` call; the answer is the new status. */
  const change = async (call: () => Promise<McpStatus>): Promise<boolean> => {
    setBusy(true);
    try {
      applyMcpStatus(await call());
      return true;
    } catch (e) {
      ui.toastError(e);
      return false;
    } finally {
      setBusy(false);
    }
  };

  if (!status) return <div className="muted">{t("common.loading")}</div>;

  const state = !status.enabled ? "off" : status.running ? "running" : status.lastError ? "error" : "starting";
  const token = status.token ?? "";
  const config = status.clientConfig ?? "";
  const command = mcpCommand(status.clientConfig);
  const windows = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);
  const installPrompt = command ? mcpInstallPrompt({ lang, command, windows }) : "";

  return (
    <>
      <h3 className="set-h">{t("settings.ai")}</h3>
      <p className="set-p">{t("ai.intro")}</p>

      <Group title={t("ai.access")}>
        <Row label={t("ai.enable")} hint={t("ai.enable.hint")}>
          <Switch
            label={t("ai.enable")}
            checked={status.enabled}
            disabled={busy}
            onChange={(enabled) => void change(() => api.mcpSetEnabled(enabled))}
          />
        </Row>
        <Row
          label={t("ai.allowControl")}
          hint={t(status.allowControl ? "ai.allowControl.on" : "ai.allowControl.off")}
        >
          <Switch
            warn
            label={t("ai.allowControl")}
            checked={status.allowControl}
            disabled={busy}
            onChange={(allow) => {
              // Widening what an AI may do is confirmed; narrowing it never is.
              if (allow) setConfirm("allowControl");
              else void change(() => api.mcpSetAllowControl(false));
            }}
          />
        </Row>
        {status.allowControl && (
          <div className="ws-note warn set-note">
            <IconAlertTriangle size={16} aria-hidden />
            <div>{t("ai.allowControl.warning")}</div>
          </div>
        )}
        <div className="ws-note set-note">
          <IconShieldLock size={16} aria-hidden />
          <div>{t("ai.limits")}</div>
        </div>
      </Group>

      <Group title={t("ai.connection")}>
        <Row label={t("ai.status")}>
          <span className={`set-status is-${state}`}>
            <span className="set-status-dot" aria-hidden />
            {state === "error" ? t("ai.status.error", { error: status.lastError ?? "" }) : t(`ai.status.${state}`)}
          </span>
        </Row>
        <Row label={t("ai.port")} hint={t("ai.port.hint")} htmlFor="set-ai-port">
          <CommitNumber
            id="set-ai-port"
            value={status.port}
            {...LIMITS.port}
            integer
            disabled={busy}
            onCommit={(port) => void change(() => api.mcpSetPort(port))}
          />
        </Row>
        {status.enabled ? (
          <>
            <Row label={t("ai.url")} hint={t("ai.url.hint")}>
              <span className="set-inline">
                <code className="set-code selectable">{status.url ?? "—"}</code>
                {status.url && <CopyButton iconOnly text={status.url} label={t("ai.url.copy")} />}
              </span>
            </Row>
            <Row label={t("ai.token")} hint={t("ai.token.hint")}>
              <span className="set-inline">
                <code className={`set-code${reveal ? " selectable" : ""}`} aria-label={t("ai.token")}>
                  {token ? (reveal ? token : maskToken(token)) : "—"}
                </code>
                <button
                  type="button"
                  className="ws-icon-btn"
                  disabled={!token}
                  aria-pressed={reveal}
                  aria-label={t(reveal ? "ai.token.hide" : "ai.token.show")}
                  title={t(reveal ? "ai.token.hide" : "ai.token.show")}
                  onClick={() => setReveal((v) => !v)}
                >
                  {reveal ? <IconEyeOff size={14} /> : <IconEye size={14} />}
                </button>
                <CopyButton iconOnly text={token} label={t("ai.token.copy")} />
                <button
                  type="button"
                  className="ws-icon-btn"
                  disabled={busy || !token}
                  aria-label={t("ai.token.regenerate")}
                  title={t("ai.token.regenerate")}
                  onClick={() => setConfirm("regenerate")}
                >
                  <IconRefresh size={14} />
                </button>
              </span>
            </Row>
            <div className="set-block set-install">
              <div className="set-block-head">
                <div>
                  <div className="set-row-label">{t("ai.install")}</div>
                  <div className="set-row-hint">{t("ai.install.hint")}</div>
                </div>
                <CopyButton text={installPrompt} label={t("ai.install.copy")} />
              </div>
            </div>
            <div className="set-block">
              <div className="set-block-head">
                <div>
                  <div className="set-row-label">{t("ai.config")}</div>
                  <div className="set-row-hint">{t("ai.config.hint")}</div>
                </div>
                <CopyButton text={config} label={t("ai.config.copy")} />
              </div>
              <pre className={`set-pre${reveal ? " selectable" : ""}`}>{config ? (reveal ? config : maskSecret(config, status.token)) : "—"}</pre>
            </div>
          </>
        ) : (
          <div className="set-row-hint set-off-hint">{t("ai.connection.off")}</div>
        )}
      </Group>

      <Group title={t("ai.tools")}>
        <ToolList tools={tools} allowControl={status.allowControl} />
      </Group>

      <Group title={t("ai.activity")}>
        {activity.length === 0 ? (
          <div className="set-empty">{t("ai.activity.empty")}</div>
        ) : (
          <ol className="set-activity" aria-label={t("ai.activity")}>
            {[...activity].reverse().map((a, index) => (
              <li key={`${a.ts}-${index}`} className={a.ok ? "" : "is-failed"}>
                <span className="set-activity-time">{clockTime(a.ts)}</span>
                <span className={`set-activity-mark ${a.ok ? "ok" : "bad"}`} title={t(a.ok ? "ai.activity.ok" : "ai.activity.failed")}>
                  {a.ok ? <IconCheck size={12} aria-hidden /> : <IconX size={12} aria-hidden />}
                </span>
                <code className="set-activity-tool">{a.tool}</code>
                {a.control && <span className="chip warn">{t("ai.tool.control")}</span>}
                <span className="set-activity-summary selectable">{a.summary}</span>
              </li>
            ))}
          </ol>
        )}
      </Group>

      <Dialog
        open={confirm === "allowControl"}
        title={t("ai.allowControl.confirm.title")}
        onClose={() => setConfirm(null)}
        strict
        busy={busy}
        footer={
          <>
            <button type="button" className="btn" data-autofocus onClick={() => setConfirm(null)} disabled={busy}>
              {t("common.cancel")}
            </button>
            <button
              type="button"
              className="btn danger"
              disabled={busy}
              onClick={() => void change(() => api.mcpSetAllowControl(true)).then(() => setConfirm(null))}
            >
              {t("ai.allowControl.confirm.yes")}
            </button>
          </>
        }
      >
        <p>{t("ai.allowControl.confirm.body")}</p>
        <p className="muted">{t("ai.limits")}</p>
      </Dialog>

      <Dialog
        open={confirm === "regenerate"}
        title={t("ai.token.regenerate")}
        onClose={() => setConfirm(null)}
        strict
        busy={busy}
        footer={
          <>
            <button type="button" className="btn" data-autofocus onClick={() => setConfirm(null)} disabled={busy}>
              {t("common.cancel")}
            </button>
            <button
              type="button"
              className="btn primary"
              disabled={busy}
              onClick={() =>
                void change(() => api.mcpRegenerateToken()).then((ok) => {
                  setConfirm(null);
                  if (ok) ui.toast("success", t("ai.token.regenerated"));
                })
              }
            >
              {t("ai.token.regenerate.yes")}
            </button>
          </>
        }
      >
        <p>{t("ai.token.regenerate.body")}</p>
      </Dialog>
    </>
  );
}

/** The servers' descriptions are written for the AI; the list shows their first sentence. */
function firstSentence(text: string): string {
  const end = text.search(/[.!?](\s|$)/);
  return end < 0 ? text : text.slice(0, end + 1);
}

function ToolList({ tools, allowControl }: { tools: McpToolSummary[] | null; allowControl: boolean }) {
  const t = useT();
  if (tools === null) return <div className="muted">{t("common.loading")}</div>;
  if (tools.length === 0) return <div className="set-empty">{t("ai.tools.none")}</div>;
  const readOnly = tools.filter((tool) => !tool.control);
  const control = tools.filter((tool) => tool.control);
  const list = (items: McpToolSummary[], blocked: boolean) => (
    <ul className={`set-tools${blocked ? " is-blocked" : ""}`}>
      {items.map((tool) => (
        <li key={tool.name}>
          <code className="set-tool-name">{tool.name}</code>
          <span className="set-tool-desc" title={tool.description}>
            {firstSentence(tool.description)}
          </span>
        </li>
      ))}
    </ul>
  );
  return (
    <>
      {readOnly.length > 0 && (
        <details className="set-tools-group">
          <summary className="set-tools-head">
            <IconChevronRight size={14} className="set-tools-chevron" aria-hidden />
            <span className="chip ok">{t("ai.tool.readOnly")}</span>
            <span className="set-row-hint">{t("ai.tools.readOnly.hint", { n: readOnly.length })}</span>
          </summary>
          {list(readOnly, false)}
        </details>
      )}
      {control.length > 0 && (
        <details className="set-tools-group">
          <summary className="set-tools-head">
            <IconChevronRight size={14} className="set-tools-chevron" aria-hidden />
            <span className="chip warn">
              {!allowControl && <IconLock size={11} aria-hidden />}
              {t("ai.tool.control")}
            </span>
            <span className="set-row-hint">
              {t(allowControl ? "ai.tools.control.allowed" : "ai.tools.control.blocked", { n: control.length })}
            </span>
          </summary>
          {list(control, !allowControl)}
        </details>
      )}
    </>
  );
}
