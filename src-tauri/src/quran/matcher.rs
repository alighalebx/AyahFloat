use serde::Serialize;
use strsim::normalized_levenshtein;

use super::db::QuranDb;
use super::normalizer::normalize_arabic;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AyahMatch {
    pub surah_name: String,
    pub surah_name_en: String,
    pub surah_number: u16,
    pub ayah_number: u16,
    pub text_uthmani: String,
    pub text_en: Option<String>,
    pub confidence: f64,
    pub mode: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecitationMode {
    Discovery,
    Tracking {
        current_idx: usize,
        consecutive_misses: u8,
    },
}

pub struct RecitationStateMachine {
    mode: RecitationMode,
    discovery_threshold: f64,
    tracking_threshold: f64,
    max_consecutive_misses: u8,
}

impl Default for RecitationStateMachine {
    fn default() -> Self {
        Self::new(0.72, 0.62, 3)
    }
}

impl RecitationStateMachine {
    pub fn new(
        discovery_threshold: f64,
        tracking_threshold: f64,
        max_consecutive_misses: u8,
    ) -> Self {
        Self {
            mode: RecitationMode::Discovery,
            discovery_threshold,
            tracking_threshold,
            max_consecutive_misses,
        }
    }

    pub fn mode(&self) -> RecitationMode {
        self.mode
    }

    pub fn reset(&mut self) {
        self.mode = RecitationMode::Discovery;
    }

    /// Processes a raw Whisper Arabic transcript strictly as a search pointer
    /// and returns a verified Quran entry if confidence exceeds threshold.
    pub fn process_transcript(
        &mut self,
        raw_whisper_text: &str,
        db: &QuranDb,
    ) -> Option<AyahMatch> {
        if db.is_empty() {
            return None;
        }

        let query_clean = normalize_arabic(raw_whisper_text);
        let char_len = query_clean.chars().count();
        if char_len < 4 {
            return None;
        }

        match self.mode {
            RecitationMode::Discovery => self.run_discovery(&query_clean, db),
            RecitationMode::Tracking {
                current_idx,
                consecutive_misses,
            } => {
                let window = db.window_indices(current_idx);
                let mut best: Option<(usize, f64, f64)> = None;

                for &idx in &window {
                    if let Some(entry) = db.get(idx) {
                        let raw_score = similarity_score(&query_clean, &entry.text_clean);
                        // Gentle forward bias toward A+1 so sequential recitation advances smoothly
                        let biased_score = if idx == current_idx + 1 {
                            raw_score + 0.015
                        } else {
                            raw_score
                        };
                        if best
                            .map(|(_, b_biased, _)| biased_score > b_biased)
                            .unwrap_or(true)
                        {
                            best = Some((idx, biased_score, raw_score));
                        }
                    }
                }

                if let Some((best_idx, _, raw_score)) = best {
                    if raw_score >= self.tracking_threshold {
                        self.mode = RecitationMode::Tracking {
                            current_idx: best_idx,
                            consecutive_misses: 0,
                        };
                        return db.get(best_idx).map(|entry| AyahMatch {
                            surah_name: entry.surah_name_ar.clone(),
                            surah_name_en: entry.surah_name_en.clone(),
                            surah_number: entry.surah_number,
                            ayah_number: entry.ayah_number,
                            text_uthmani: entry.text_uthmani.clone(),
                            text_en: entry.text_en.clone(),
                            confidence: raw_score.clamp(0.0, 1.0),
                            mode: "tracking".to_string(),
                        });
                    }
                }

                let next_misses = consecutive_misses.saturating_add(1);
                if next_misses >= self.max_consecutive_misses {
                    self.mode = RecitationMode::Discovery;
                    return self.run_discovery(&query_clean, db);
                }

                self.mode = RecitationMode::Tracking {
                    current_idx,
                    consecutive_misses: next_misses,
                };
                None
            }
        }
    }

    fn run_discovery(&mut self, query_clean: &str, db: &QuranDb) -> Option<AyahMatch> {
        let char_len = query_clean.chars().count();
        let mut best: Option<(usize, f64)> = None;

        for (idx, entry) in db.all().iter().enumerate() {
            // Guard against ultra-short noise matching short Muqatta'at (e.g. "الم")
            if char_len < 7 && query_clean != entry.text_clean {
                continue;
            }
            let score = similarity_score(query_clean, &entry.text_clean);
            if best.map(|(_, b)| score > b).unwrap_or(true) {
                best = Some((idx, score));
            }
        }

        if let Some((best_idx, score)) = best {
            if score >= self.discovery_threshold {
                self.mode = RecitationMode::Tracking {
                    current_idx: best_idx,
                    consecutive_misses: 0,
                };
                return db.get(best_idx).map(|entry| AyahMatch {
                    surah_name: entry.surah_name_ar.clone(),
                    surah_name_en: entry.surah_name_en.clone(),
                    surah_number: entry.surah_number,
                    ayah_number: entry.ayah_number,
                    text_uthmani: entry.text_uthmani.clone(),
                    text_en: entry.text_en.clone(),
                    confidence: score.clamp(0.0, 1.0),
                    mode: "discovery".to_string(),
                });
            }
        }

        None
    }
}

/// Computes fuzzy similarity in `[0.0, 1.0]` between normalized Arabic strings.
/// Supports both full-ayah matches and sliding word-window matches for long Ayat
/// (where a 4-second chunk captures a phrase) or multi-ayah chunks.
pub fn similarity_score(query_clean: &str, candidate_clean: &str) -> f64 {
    if query_clean.is_empty() || candidate_clean.is_empty() {
        return 0.0;
    }

    let mut best = normalized_levenshtein(query_clean, candidate_clean);
    if best >= 0.99 {
        return best;
    }

    let q_words: Vec<&str> = query_clean.split_whitespace().collect();
    let c_words: Vec<&str> = candidate_clean.split_whitespace().collect();

    // Case 1: Candidate Ayah is much longer than the 4-second Whisper chunk
    // (e.g., Ayat al-Kursi). Slide a word window across candidate_clean.
    if c_words.len() > q_words.len() + 1
        && q_words.len() >= 3
        && query_clean.chars().count() >= 14
        && q_words.iter().any(|qw| c_words.contains(qw))
    {
        for win_size in [q_words.len().saturating_sub(1), q_words.len(), q_words.len() + 1] {
            if win_size >= 3 && win_size <= c_words.len() {
                for window in c_words.windows(win_size) {
                    let slice = window.join(" ");
                    let score = normalized_levenshtein(query_clean, &slice) * 0.96;
                    if score > best {
                        best = score;
                    }
                }
            }
        }
    }

    // Case 2: Whisper chunk spans multiple short Ayat (e.g., Al-Ikhlas).
    // Slide a word window across query_clean to match candidate_clean.
    if q_words.len() > c_words.len() + 1
        && c_words.len() >= 2
        && c_words.iter().any(|cw| q_words.contains(cw))
    {
        for win_size in [c_words.len().saturating_sub(1), c_words.len(), c_words.len() + 1] {
            if win_size >= 2 && win_size <= q_words.len() {
                for window in q_words.windows(win_size) {
                    let slice = window.join(" ");
                    let score = normalized_levenshtein(&slice, candidate_clean) * 0.95;
                    if score > best {
                        best = score;
                    }
                }
            }
        }
    }

    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn load_test_db() -> QuranDb {
        let full_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("quran.json");
        QuranDb::load_from_paths(&[full_path])
    }

    #[test]
    fn loads_full_6236_ayah_dataset() {
        let db = load_test_db();
        assert_eq!(db.len(), 6236);
        assert!(db.is_full_dataset());
    }

    #[test]
    fn discovery_locks_on_fatiha_with_minor_whisper_noise() {
        let db = load_test_db();
        let mut sm = RecitationStateMachine::default();

        // Standard Arabic spelling ("العالمين" vs Uthmani "العلمين")
        let m = sm
            .process_transcript("الحمد لله رب العالمين", &db)
            .expect("should match Al-Fatiha 1:2");

        assert_eq!(m.surah_number, 1);
        assert_eq!(m.ayah_number, 2);
        assert_eq!(m.mode, "discovery");
        assert!(m.confidence >= 0.72);
        assert!(matches!(sm.mode(), RecitationMode::Tracking { .. }));
    }

    #[test]
    fn tracking_advances_sequentially_and_across_surah_boundary() {
        let db = load_test_db();
        let mut sm = RecitationStateMachine::default();

        // Lock onto Surah 112 (Al-Ikhlas) Ayah 3
        let m1 = sm
            .process_transcript("لم يلد ولم يولد", &db)
            .expect("should match 112:3");
        assert_eq!((m1.surah_number, m1.ayah_number), (112, 3));

        // Advance to 112:4
        let m2 = sm
            .process_transcript("ولم يكن له كفوا احد", &db)
            .expect("should match 112:4");
        assert_eq!((m2.surah_number, m2.ayah_number), (112, 4));
        assert_eq!(m2.mode, "tracking");

        // Roll over to Surah 113 (Al-Falaq) Ayah 1
        let m3 = sm
            .process_transcript("قل اعوذ برب الفلق", &db)
            .expect("should roll over to 113:1");
        assert_eq!((m3.surah_number, m3.ayah_number), (113, 1));
        assert_eq!(m3.mode, "tracking");
    }

    #[test]
    fn matches_partial_clause_of_long_ayah() {
        let db = load_test_db();
        let mut sm = RecitationStateMachine::default();

        let m = sm
            .process_transcript("الله لا اله الا هو الحي القيوم لا تاخذه سنة ولا نوم", &db)
            .expect("should match Ayat al-Kursi 2:255");
        assert_eq!((m.surah_number, m.ayah_number), (2, 255));
    }

    #[test]
    fn reverts_to_discovery_after_three_misses_and_relocks() {
        let db = load_test_db();
        let mut sm = RecitationStateMachine::default();

        // Start tracking at 1:2
        assert!(sm.process_transcript("الحمد لله رب العالمين", &db).is_some());

        // Simulate user scrubbing to Surah 112 (Al-Ikhlas):
        // Miss 1 & 2 stay in Tracking, Miss 3 reverts to Discovery and re-locks on 112:1.
        let r1 = sm.process_transcript("قل هو الله احد", &db);
        assert!(r1.is_none());
        let r2 = sm.process_transcript("قل هو الله احد", &db);
        assert!(r2.is_none());
        let r3 = sm
            .process_transcript("قل هو الله احد", &db)
            .expect("third miss should revert to discovery and re-lock");
        assert_eq!((r3.surah_number, r3.ayah_number), (112, 1));
        assert_eq!(r3.mode, "discovery");
    }
}
