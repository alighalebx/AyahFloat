import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { AyahMatch, InitialState, OverlaySettings } from "../types";

const DEFAULT_SETTINGS: OverlaySettings = {
  fontSize: 32,
  bgOpacity: 0.65,
  showTranslation: false,
  targetProcess: null,
};

export function OverlayView() {
  const [ayah, setAyah] = useState<AyahMatch | null>(null);
  const [settings, setSettings] = useState<OverlaySettings>(DEFAULT_SETTINGS);
  const [isLocked, setIsLocked] = useState(false);
  const [isListening, setIsListening] = useState(false);
  const [status, setStatus] = useState("idle");

  useEffect(() => {
    invoke<InitialState>("get_initial_state")
      .then((init) => {
        setSettings(init.settings);
        setIsLocked(init.isLocked);
        setIsListening(init.isListening);
        setStatus(init.status);
        if (init.lastAyah) {
          setAyah(init.lastAyah);
        }
      })
      .catch(() => {});

    const unlistenAyah = listen<AyahMatch>("ayah-matched", (event) => {
      setAyah(event.payload);
    });
    const unlistenSettings = listen<OverlaySettings>("settings-changed", (event) => {
      setSettings(event.payload);
    });
    const unlistenLock = listen<boolean>("lock-changed", (event) => {
      setIsLocked(event.payload);
    });
    const unlistenStatus = listen<string>("status-changed", (event) => {
      setStatus(event.payload);
      setIsListening(event.payload === "listening");
    });

    return () => {
      unlistenAyah.then((fn) => fn());
      unlistenSettings.then((fn) => fn());
      unlistenLock.then((fn) => fn());
      unlistenStatus.then((fn) => fn());
    };
  }, []);

  const handleToggleListening = async () => {
    try {
      if (isListening) {
        await invoke("stop_listening");
      } else {
        await invoke("start_listening");
      }
    } catch {
      // Open controls if model is missing or process is unavailable
      await invoke("toggle_controls_window").catch(() => {});
    }
  };

  const handleLock = () => {
    invoke("set_lock", { locked: true }).catch(() => {});
  };

  const handleOpenControls = () => {
    invoke("toggle_controls_window").catch(() => {});
  };

  // When locked and no ayah matched yet, keep overlay completely invisible.
  if (isLocked && !ayah) {
    return <div className="overlay-root locked" />;
  }

  const cardStyle = {
    backgroundColor: `rgba(11, 16, 23, ${settings.bgOpacity})`,
    backdropFilter: settings.bgOpacity > 0.05 ? "blur(10px)" : "none",
  };

  return (
    <div className={`overlay-root ${isLocked ? "locked" : "unlocked"}`}>
      {!isLocked && (
        <div className={`overlay-toolbar ${!ayah ? "always-show" : ""}`}>
          <div className="drag-grip" data-tauri-drag-region>
            <span
              className={`status-dot ${
                isListening ? "listening" : status.startsWith("error:") ? "error" : ""
              }`}
            />
            <span data-tauri-drag-region>
              AyahFloat • Drag to position
            </span>
          </div>
          <div className="toolbar-actions">
            <button
              type="button"
              className={`icon-btn primary ${isListening ? "active" : ""}`}
              onClick={handleToggleListening}
            >
              {isListening ? "Stop" : "Listen"}
            </button>
            <button
              type="button"
              className="icon-btn"
              onClick={handleLock}
              title="Lock click-through (Ctrl+Shift+L)"
            >
              Lock
            </button>
            <button
              type="button"
              className="icon-btn"
              onClick={handleOpenControls}
              title="Open Controls"
            >
              Controls
            </button>
          </div>
        </div>
      )}

      {(ayah || !isLocked) && (
        <div
          className={`subtitle-card ${settings.bgOpacity <= 0.02 ? "transparent-bg" : ""}`}
          style={cardStyle}
        >
          {ayah ? (
            <div
              key={`${ayah.surahNumber}:${ayah.ayahNumber}`}
              className="ayah-content"
            >
              <div className="surah-chip" dir="rtl">
                <span>{ayah.surahName}</span>
                <span>•</span>
                <span>الآية {ayah.ayahNumber}</span>
              </div>
              <p
                className="ayah-arabic"
                dir="rtl"
                lang="ar"
                style={{ fontSize: `${settings.fontSize}px` }}
              >
                {ayah.textUthmani}
              </p>
              {settings.showTranslation && ayah.textEn && (
                <p className="ayah-english" dir="ltr">
                  {ayah.textEn}
                </p>
              )}
            </div>
          ) : (
            <div className="idle-hint">
              {isListening
                ? "Listening for Quran recitation…"
                : "Hover to drag/resize • Open Controls to pick a browser or press Listen"}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
