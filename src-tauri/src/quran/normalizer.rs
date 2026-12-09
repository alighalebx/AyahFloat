/// Normalizes Arabic text for consistent fuzzy matching between
/// Whisper ASR transcripts and the verified Uthmani Quran dataset.
///
/// Rules:
/// - Strip all tashkeel/diacritics, dagger alef, Quranic annotation marks,
///   tatweel, and Arabic presentation forms.
/// - Unify Alef variants (`أ`, `إ`, `آ`, `ٱ`) -> `ا`.
/// - Unify Ta Marbuta (`ة`) -> `ه`.
/// - Unify Alef Maksura (`ى`) -> `ي`.
/// - Strip non-Arabic punctuation/digits and collapse whitespace.
pub fn normalize_arabic(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_space = true;

    for ch in input.chars() {
        if is_arabic_diacritic_or_mark(ch) {
            continue;
        }

        let mapped = match ch {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            c if ('\u{0621}'..='\u{064A}').contains(&c) => c,
            _ => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
                continue;
            }
        };

        out.push(mapped);
        prev_space = false;
    }

    if out.ends_with(' ') {
        out.pop();
    }

    out
}

#[inline]
fn is_arabic_diacritic_or_mark(ch: char) -> bool {
    matches!(
        ch,
        '\u{0610}'..='\u{061A}'
            | '\u{0640}'
            | '\u{064B}'..='\u{065F}'
            | '\u{0670}'
            | '\u{06D6}'..='\u{06ED}'
            | '\u{FE70}'..='\u{FEFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_tashkeel_and_unifies_letters() {
        let uthmani = "بِسْمِ ٱللَّهِ ٱلرَّحْمَٰنِ ٱلرَّحِيمِ";
        assert_eq!(normalize_arabic(uthmani), "بسم الله الرحمن الرحيم");
    }

    #[test]
    fn unifies_alef_ta_marbuta_and_alef_maksura() {
        let input = "أَإِآٱ هُدًى رَحْمَةً — صِرَٰطَ";
        assert_eq!(normalize_arabic(input), "اااا هدي رحمه صرط");
    }

    #[test]
    fn removes_quranic_pause_marks_and_tatweel() {
        let input = "ذَٰلِكَ ٱلْكِتَٰبُ لَا رَيْبَ ۛ فِيهِ ۛ هُدًۭى لِّلْمُتَّقِينَ";
        assert_eq!(
            normalize_arabic(input),
            "ذلك الكتب لا ريب فيه هدي للمتقين"
        );
    }
}
