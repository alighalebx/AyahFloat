use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::normalizer::normalize_arabic;

const FALLBACK_SUBSET_JSON: &str = include_str!("fallback_subset.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AyahEntry {
    pub surah_number: u16,
    pub surah_name_ar: String,
    pub surah_name_en: String,
    pub ayah_number: u16,
    pub text_uthmani: String,
    #[serde(default)]
    pub text_clean: String,
    #[serde(default)]
    pub text_en: Option<String>,
}

pub struct QuranDb {
    ayahs: Vec<AyahEntry>,
    surah_ayah_index: HashMap<(u16, u16), usize>,
    full_dataset_loaded: bool,
}

impl QuranDb {
    /// Attempts to load the full 6,236-ayah dataset from candidate paths,
    /// falling back to the compile-time embedded subset if none exist or parse.
    pub fn load_from_paths(candidates: &[PathBuf]) -> Self {
        for path in candidates {
            if path.is_file() {
                if let Ok(raw) = fs::read_to_string(path) {
                    if let Ok(entries) = serde_json::from_str::<Vec<AyahEntry>>(&raw) {
                        if !entries.is_empty() {
                            return Self::from_entries(entries, true);
                        }
                    }
                }
            }
        }

        Self::from_embedded_subset()
    }

    pub fn from_embedded_subset() -> Self {
        let entries: Vec<AyahEntry> = serde_json::from_str(FALLBACK_SUBSET_JSON)
            .expect("embedded fallback_subset.json must be valid JSON");
        Self::from_entries(entries, false)
    }

    fn from_entries(mut entries: Vec<AyahEntry>, from_external_file: bool) -> Self {
        let mut surah_ayah_index = HashMap::with_capacity(entries.len());

        for (idx, entry) in entries.iter_mut().enumerate() {
            if entry.text_clean.is_empty() {
                entry.text_clean = normalize_arabic(&entry.text_uthmani);
            }
            surah_ayah_index.insert((entry.surah_number, entry.ayah_number), idx);
        }

        let full_dataset_loaded = from_external_file && entries.len() >= 6236;

        Self {
            ayahs: entries,
            surah_ayah_index,
            full_dataset_loaded,
        }
    }

    pub fn len(&self) -> usize {
        self.ayahs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ayahs.is_empty()
    }

    pub fn is_full_dataset(&self) -> bool {
        self.full_dataset_loaded
    }

    pub fn all(&self) -> &[AyahEntry] {
        &self.ayahs
    }

    pub fn get(&self, idx: usize) -> Option<&AyahEntry> {
        self.ayahs.get(idx)
    }

    pub fn find_index(&self, surah_number: u16, ayah_number: u16) -> Option<usize> {
        self.surah_ayah_index
            .get(&(surah_number, ayah_number))
            .copied()
    }

    /// Returns candidate indices `[A-1, A, A+1, A+2]` clamped to valid bounds.
    /// Sequential ordering naturally handles end-of-Surah -> next Surah Ayah 1.
    pub fn window_indices(&self, current_idx: usize) -> Vec<usize> {
        if self.ayahs.is_empty() {
            return Vec::new();
        }
        let start = current_idx.saturating_sub(1);
        let end = (current_idx + 2).min(self.ayahs.len() - 1);
        (start..=end).collect()
    }
}
