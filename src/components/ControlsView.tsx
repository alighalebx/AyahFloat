import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  AudioProcessInfo,
  InitialState,
  ModelDownloadProgress,
  ModelStatus,
  OverlaySettings,
} from "../types";

const DEFAULT_SETTINGS: OverlaySettings = {
  fontSize: 32,
  bgOpacity: 0.65,
  showTranslation: false,
  targetProcess: null,
};

export function ControlsView() {
  const [settings, setSettings] = useState<OverlaySettings>(DEFAULT_SETTINGS);
  const [processes, setProcesses] = useState<AudioProcessInfo[]>([]);
  const [isLocked, setIsLocked] = useState(false);
  const [isListening, setIsListening] = useState(false);
  const [status, setStatus] = useState("idle");
  const [audioLevel, setAudioLevel] = useState(0);
  const [modelStatus, setModelStatus] = useState<ModelStatus | null>(null);
  const [downloadProgress, setDownloadProgress] =
    useState<ModelDownloadProgress | null>(null);
  const [quranInfo, setQuranInfo] = useState({ count: 0, full: false });
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const refreshProcesses = useCallback(async () => {
    try {
      const list = await invoke<AudioProcessInfo[]>("list_processes");
      setProcesses(list);
    } catch {
      // ignore transient process scan error
    }
  }, []);

  useEffect(() => {
    invoke<InitialState>("get_initial_state")
      .then((init) => {
        setSettings(init.settings);
        setIsLocked(init.isLocked);
        setIsListening(init.isListening);
        setStatus(init.status);
        setModelStatus(init.modelStatus);
        setQuranInfo({ count: init.quranCount, full: init.fullQuranLoaded });
      })
      .catch(() => {});

    refreshProcesses();

    const unlistenLock = listen<boolean>("lock-changed", (e) => {
      setIsLocked(e.payload);
    });
    const unlistenStatus = listen<string>("status-changed", (e) => {
      setStatus(e.payload);
      setIsListening(e.payload === "listening");
      if (e.payload.startsWith("error:")) {
        setErrorMsg(e.payload.slice("error:".length));
      }
    });
    const unlistenLevel = listen<number>("audio-level", (e) => {
      setAudioLevel(e.payload);
    });
    const unlistenDl = listen<ModelDownloadProgress>(
      "model-download-progress",
      (e) => {
        setDownloadProgress(e.payload);
        if (e.payload.status === "ready") {
          invoke<ModelStatus>("get_model_status")
            .then(setModelStatus)
            .catch(() => {});
        }
      }
    );

    return () => {
      unlistenLock.then((fn) => fn());
      unlistenStatus.then((fn) => fn());
      unlistenLevel.then((fn) => fn());
      unlistenDl.then((fn) => fn());
    };
  }, [refreshProcesses]);

  const commitSettings = async (next: OverlaySettings) => {
    setSettings(next);
    try {
      await invoke("update_settings", { settings: next });
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const handleToggleListening = async () => {
    setErrorMsg(null);
    setBusy(true);
    try {
      if (isListening) {
        await invoke("stop_listening");
      } else {
        await invoke("start_listening");
      }
    } catch (e) {
      setErrorMsg(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleToggleLock = async () => {
    try {
      await invoke("set_lock", { locked: !isLocked });
    } catch (e) {
      setErrorMsg(String(e));
    }
  };

  const handleDownloadModel = async (variant: "quran" | "base") => {
    setErrorMsg(null);
    setDownloadProgress({
      downloaded: 0,
      total: null,
      percent: 0,
      status: "downloading",
    });
    try {
      const updated = await invoke<ModelStatus>("download_model", { variant });
      setModelStatus(updated);
      setStatus("idle");
    } catch (e) {
      setErrorMsg(String(e));
      setDownloadProgress(null);
    }
  };

  const isDownloading = downloadProgress?.status === "downloading";
  const levelPercent = Math.min(100, Math.round(audioLevel * 500));

  const statusPillClass =
    isListening
      ? "listening"
      : status === "model_missing"
      ? "warning"
      : status.startsWith("error:")
      ? "error"
      : "";

  const statusLabel = isListening
    ? "Listening"
    : status === "model_missing"
    ? "Model Missing"
    : status.startsWith("error:")
    ? "Error"
    : "Idle";

  return (
    <div className="controls-root">
      <div className="controls-header">
        <div className="brand">
          <h1>AyahFloat</h1>
          <span>Real-time Quranic PiP Subtitle Overlay</span>
        </div>
        <span className={`status-pill ${statusPillClass}`}>{statusLabel}</span>
      </div>

      {errorMsg && <div className="error-banner">{errorMsg}</div>}

      <div className="panel-card">
        <div className="row-between">
          <span className="section-label">Target Audio Process</span>
          <button type="button" className="btn" onClick={refreshProcesses}>
            Refresh
          </button>
        </div>

        <div className="row">
          <select
            className="process-select"
            value={settings.targetProcess ?? ""}
            disabled={isListening}
            onChange={(e) =>
              commitSettings({
                ...settings,
                targetProcess: e.target.value || null,
              })
            }
          >
            <option value="">Default System Audio (Loopback)</option>
            {processes.map((proc) => (
              <option key={proc.name} value={proc.name}>
                {proc.isBrowser ? "Browser: " : ""}
                {proc.displayName} (PID {proc.rootPid})
              </option>
            ))}
          </select>
        </div>

        <div className="row-between">
          <span className="muted-text">Audio Energy (VAD)</span>
          <span className="muted-text">{levelPercent}%</span>
        </div>
        <div className="meter-track">
          <div className="meter-fill" style={{ width: `${levelPercent}%` }} />
        </div>

        <div className="row">
          <button
            type="button"
            className={`btn ${isListening ? "btn-danger" : "btn-primary"}`}
            style={{ flex: 1 }}
            disabled={busy || isDownloading}
            onClick={handleToggleListening}
          >
            {isListening ? "Stop Listening" : "Start Listening"}
          </button>
          <button
            type="button"
            className="btn"
            onClick={handleToggleLock}
            title="Toggle click-through overlay lock"
          >
            {isLocked ? "Unlock Overlay" : "Lock Overlay"}{" "}
            <span className="kbd">Ctrl+Shift+L</span>
          </button>
        </div>
      </div>

      <div className="panel-card">
        <div className="row-between">
          <span className="section-label">Subtitle Appearance</span>
          <button
            type="button"
            className="btn"
            onClick={() => invoke("emit_preview_ayah").catch(() => {})}
          >
            Preview Ayah
          </button>
        </div>

        <div className="slider-row">
          <div className="row-between">
            <span className="muted-text">Arabic Font Size</span>
            <span className="muted-text">{settings.fontSize}px</span>
          </div>
          <input
            type="range"
            min={20}
            max={56}
            step={1}
            value={settings.fontSize}
            onChange={(e) =>
              commitSettings({
                ...settings,
                fontSize: Number(e.target.value),
              })
            }
          />
        </div>

        <div className="slider-row">
          <div className="row-between">
            <span className="muted-text">Background Opacity</span>
            <span className="muted-text">
              {Math.round(settings.bgOpacity * 100)}%
            </span>
          </div>
          <input
            type="range"
            min={0}
            max={0.9}
            step={0.05}
            value={settings.bgOpacity}
            onChange={(e) =>
              commitSettings({
                ...settings,
                bgOpacity: Number(e.target.value),
              })
            }
          />
        </div>

        <label className="row-between" style={{ cursor: "pointer" }}>
          <span className="muted-text">Show English Translation (Sahih)</span>
          <input
            type="checkbox"
            checked={settings.showTranslation}
            onChange={(e) =>
              commitSettings({
                ...settings,
                showTranslation: e.target.checked,
              })
            }
          />
        </label>
      </div>

      <div className="panel-card">
        <div className="row-between">
          <span className="section-label">Local ASR & Quran Dataset</span>
          <span className="muted-text">
            {quranInfo.count.toLocaleString()} Ayat
          </span>
        </div>

        {modelStatus?.ready ? (
          <div className="muted-text">
            Active model: <strong>{modelStatus.modelName}</strong>
          </div>
        ) : (
          <>
            <div className="muted-text">
              No Whisper model found. Download the quantized Tarteel Quran model
              (~82 MB) to enable local recognition.
            </div>
            {isDownloading && downloadProgress && (
              <div className="slider-row">
                <div className="row-between">
                  <span className="muted-text">Downloading…</span>
                  <span className="muted-text">
                    {downloadProgress.percent.toFixed(0)}%
                  </span>
                </div>
                <div className="meter-track">
                  <div
                    className="meter-fill"
                    style={{ width: `${downloadProgress.percent}%` }}
                  />
                </div>
              </div>
            )}
            <div className="row">
              <button
                type="button"
                className="btn btn-gold"
                style={{ flex: 1 }}
                disabled={isDownloading}
                onClick={() => handleDownloadModel("quran")}
              >
                Download Tarteel Quran Whisper
              </button>
              <button
                type="button"
                className="btn"
                disabled={isDownloading}
                onClick={() => handleDownloadModel("base")}
              >
                Base Fallback
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
