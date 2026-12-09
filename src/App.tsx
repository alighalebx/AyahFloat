import { useMemo } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { OverlayView } from "./components/OverlayView";
import { ControlsView } from "./components/ControlsView";

export default function App() {
  const windowLabel = useMemo(() => {
    try {
      return getCurrentWindow().label;
    } catch {
      return "main";
    }
  }, []);

  if (windowLabel === "controls") {
    return <ControlsView />;
  }
  return <OverlayView />;
}
