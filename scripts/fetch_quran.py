import json
import re
import urllib.request
from pathlib import Path

UTHMANI_URL = "https://api.alquran.cloud/v1/quran/quran-uthmani"
SAHIH_EN_URL = "https://api.alquran.cloud/v1/quran/en.sahih"

# Exact mirror of Rust `normalizer::normalize_arabic`
STRIP_RE = re.compile(r"[\u0610-\u061A\u064B-\u065F\u0670\u06D6-\u06ED\u0640\uFE70-\uFEFF]")
NON_ARABIC_RE = re.compile(r"[^\u0621-\u064A\s]")
WS_RE = re.compile(r"\s+")

ALEF_MAP = str.maketrans({
    "أ": "ا",
    "إ": "ا",
    "آ": "ا",
    "ٱ": "ا",
    "ة": "ه",
    "ى": "ي",
})

def normalize_arabic(text: str) -> str:
    s = STRIP_RE.sub("", text)
    s = s.translate(ALEF_MAP)
    s = NON_ARABIC_RE.sub(" ", s)
    s = WS_RE.sub(" ", s).strip()
    return s

def fetch_json(url: str) -> dict:
    req = urllib.request.Request(url, headers={"User-Agent": "AyahFloat/0.1"})
    with urllib.request.urlopen(req, timeout=60) as resp:
        return json.loads(resp.read().decode("utf-8"))

def main() -> None:
    root = Path(__file__).resolve().parent.parent
    resources_dir = root / "src-tauri" / "resources"
    quran_src_dir = root / "src-tauri" / "src" / "quran"
    resources_dir.mkdir(parents=True, exist_ok=True)
    quran_src_dir.mkdir(parents=True, exist_ok=True)

    print("Fetching Uthmani Quran from AlQuran Cloud (Tanzil source)...")
    ar_data = fetch_json(UTHMANI_URL)["data"]["surahs"]
    print("Fetching Sahih International translation...")
    en_data = fetch_json(SAHIH_EN_URL)["data"]["surahs"]

    # Surah 1 Ayah 1 is the canonical Basmalah in Uthmani script.
    basmalah_uthmani = ar_data[0]["ayahs"][0]["text"].strip()
    basmalah_clean = normalize_arabic(basmalah_uthmani)
    print(f"Canonical Basmalah clean: {basmalah_clean!r}")

    entries = []
    for s_ar, s_en in zip(ar_data, en_data):
        surah_num = int(s_ar["number"])
        assert surah_num == int(s_en["number"])
        surah_name_ar = s_ar["name"]
        surah_name_en = s_ar["englishName"]

        for a_ar, a_en in zip(s_ar["ayahs"], s_en["ayahs"]):
            ayah_num = int(a_ar["numberInSurah"])
            assert ayah_num == int(a_en["numberInSurah"])
            text_uthmani = a_ar["text"].lstrip("\ufeff").strip()

            # AlQuran Cloud prepends Basmalah to Ayah 1 of Surahs 2..=114 (except 9).
            if surah_num > 1 and surah_num != 9 and ayah_num == 1:
                if text_uthmani.startswith(basmalah_uthmani):
                    stripped = text_uthmani[len(basmalah_uthmani):].strip()
                    if stripped:
                        text_uthmani = stripped
                else:
                    # Fallback prefix check via normalized word count (4 words: بسم الله الرحمن الرحيم)
                    parts = text_uthmani.split()
                    if len(parts) > 4 and normalize_arabic(" ".join(parts[:4])) == basmalah_clean:
                        text_uthmani = " ".join(parts[4:]).strip()

            text_clean = normalize_arabic(text_uthmani)
            entries.append({
                "surah_number": surah_num,
                "surah_name_ar": surah_name_ar,
                "surah_name_en": surah_name_en,
                "ayah_number": ayah_num,
                "text_uthmani": text_uthmani,
                "text_clean": text_clean,
                "text_en": a_en["text"].strip(),
            })

    assert len(entries) == 6236, f"Expected 6236 ayahs, got {len(entries)}"

    out_full = resources_dir / "quran.json"
    out_full.write_text(json.dumps(entries, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
    print(f"Wrote {len(entries)} ayahs to {out_full} ({out_full.stat().st_size / 1024:.1f} KB)")

    # Subset for compile-time fallback & unit tests:
    # Surah 1, Surah 2:1-5 + 2:255, Surah 112, 113, 114
    subset = [
        e for e in entries
        if e["surah_number"] in (1, 112, 113, 114)
        or (e["surah_number"] == 2 and (e["ayah_number"] <= 5 or e["ayah_number"] == 255))
    ]
    out_subset = quran_src_dir / "fallback_subset.json"
    out_subset.write_text(json.dumps(subset, ensure_ascii=False, indent=2), encoding="utf-8")
    print(f"Wrote {len(subset)} subset ayahs to {out_subset}")

if __name__ == "__main__":
    main()
