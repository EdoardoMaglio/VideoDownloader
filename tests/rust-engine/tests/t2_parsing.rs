//! T2 — Parsing dell'output di yt-dlp, decoding degli url, riconoscimento siti.
use vd_engine_tests::*;

/// T2.01 [OK atteso] Riga di progresso standard.
#[test]
fn t2_01_progresso_standard() {
    let mut t = blank_task();
    parse_progress(
        "[download]  42.7% of   12.34MiB at    2.10MiB/s ETA 00:05",
        &mut t,
    );
    assert!((t.progress - 42.7).abs() < 0.01);
    assert_eq!(t.speed, "2.10MiB/s");
    assert_eq!(t.eta, "00:05");
}

/// T2.02 [MEDIO] Qualunque riga [download] che contiene "at " imposta la
/// velocita': un titolo come "Live at Wembley" diventa la velocita'.
#[test]
fn t2_02_titolo_con_at_non_diventa_velocita() {
    let mut t = blank_task();
    parse_progress("[download] Downloading playlist: Queen Live at Wembley", &mut t);
    assert!(
        t.speed.is_empty(),
        "velocita' letta dal titolo: {:?}",
        t.speed
    );
}

/// T2.03 [BASSO] Download a frammenti (HLS/DASH): l'ETA si porta dietro
/// "(frag 12/200)".
#[test]
fn t2_03_eta_senza_frammenti() {
    let mut t = blank_task();
    parse_progress(
        "[download]  45.3% of ~  1.20GiB at  3.41MiB/s ETA 05:12 (frag 12/200)",
        &mut t,
    );
    assert_eq!(t.eta, "05:12", "eta sporca: {:?}", t.eta);
}

/// T2.04 [MEDIO] Un titolo con "%" sporca la percentuale.
#[test]
fn t2_04_percentuale_nel_titolo() {
    let mut t = blank_task();
    t.progress = 10.0;
    parse_progress("[download] Downloading item 3 of 9: Sconti 50% su tutto", &mut t);
    assert!(
        (t.progress - 10.0).abs() < 0.01,
        "progresso saltato a {} leggendo il titolo",
        t.progress
    );
}

/// T2.05 [OK atteso] percent_decode con sequenza %XX in fondo alla stringa.
#[test]
fn t2_05_percent_decode_fine_stringa() {
    assert_eq!(percent_decode("abc%3D"), "abc=");
}

/// T2.06 [OK atteso] UTF-8 multibyte.
#[test]
fn t2_06_percent_decode_utf8() {
    assert_eq!(percent_decode("caff%C3%A8"), "caffè");
}

/// T2.08 [OK atteso] Sottodomini nazionali Pinterest.
#[test]
fn t2_08_gallery_sottodomini() {
    assert!(is_gallery_site("https://it.pinterest.com/pin/1/"));
    assert!(is_gallery_site("https://www.instagram.com/p/x/"));
    assert!(!is_gallery_site("https://evil.com/?r=instagram.com"));
    assert!(!is_gallery_site("https://instagram.com.evil.com/x"));
}

/// T2.09 [BASSO] Host con porta o credenziali non riconosciuti.
#[test]
fn t2_09_gallery_con_porta() {
    assert!(is_gallery_site("https://www.instagram.com:443/p/x/"));
}

/// T2.10 [OK atteso] uri_encode di caratteri speciali.
#[test]
fn t2_10_uri_encode() {
    assert_eq!(uri_encode("a b&c"), "a%20b%26c");
}
