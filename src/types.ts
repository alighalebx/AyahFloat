export interface AyahMatch {
  surahName: string;
  surahNameEn: string;
  surahNumber: number;
  ayahNumber: number;
  textUthmani: string;
  textEn: string | null;
  confidence: number;
  mode: string;
}

export interface OverlaySettings {
  fontSize: number;
  bgOpacity: number;
  showTranslation: boolean;
  targetProcess: string | null;
}

export interface AudioProcessInfo {
  name: string;
  displayName: string;
  rootPid: number;
  processCount: number;
  isBrowser: boolean;
}

export interface ModelStatus {
  ready: boolean;
  modelName: string | null;
  modelPath: string | null;
  modelsDir: string;
}

export interface ModelDownloadProgress {
  downloaded: number;
  total: number | null;
  percent: number;
  status: string;
}

export interface InitialState {
  settings: OverlaySettings;
  isLocked: boolean;
  isListening: boolean;
  status: string;
  modelStatus: ModelStatus;
  quranCount: number;
  fullQuranLoaded: boolean;
  lastAyah: AyahMatch | null;
}
