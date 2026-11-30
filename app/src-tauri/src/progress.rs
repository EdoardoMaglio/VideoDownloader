// Parsing dell'output di yt-dlp: qui finisce solo cio' che aggiorna lo stato
// del task. Nucleo puro, senza Tauri.
use crate::model::Task;

pub fn parse_progress(line: &str, t: &mut Task) {
    // parsing stretto: solo le righe "[download] <numero>%" parlano di
    // progresso. Tutto il resto ("at ", "%" dentro titoli e messaggi come
    // "Live at Wembley" o "Sconti 50%") non deve toccare lo stato.
    let Some(rest) = line.strip_prefix("[download]") else {
        return;
    };
    let rest = rest.trim_start();
    // la percentuale deve venire SUBITO dopo "[download]"
    let num: String = rest
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    let Ok(v) = num.parse::<f32>() else {
        return;
    };
    if !rest[num.len()..].starts_with('%') {
        return;
    }
    t.progress = v.clamp(0.0, 100.0);
    let after = &rest[num.len() + 1..];
    if let Some(i) = after.find(" at ") {
        let s = after[i + 4..].trim_start();
        let end = s.find(" ETA").unwrap_or(s.len());
        let spd = s[..end].trim();
        if !spd.is_empty() {
            t.speed = spd.to_string();
        }
    }
    if let Some(j) = after.find("ETA ") {
        let e = after[j + 4..].trim_start();
        // gli scaricamenti a frammenti aggiungono "(frag 12/200)": via
        let end = e.find('(').unwrap_or(e.len());
        let eta = e[..end].trim();
        if !eta.is_empty() {
            t.eta = eta.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blank_task() -> Task {
        Task {
            id: 1,
            url: String::new(),
            mode: "video".into(),
            status: "attivo".into(),
            progress: 0.0,
            speed: String::new(),
            eta: String::new(),
            title: String::new(),
            file: String::new(),
            message: String::new(),
            subscription: false,
        }
    }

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

    /// T2.02 [MEDIO] Qualunque riga [download] che contiene "at " non imposta
    /// la velocita': un titolo come "Live at Wembley" non diventa la velocita'.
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

    /// T2.03 [BASSO] Download a frammenti (HLS/DASH): l'ETA non si porta
    /// dietro "(frag 12/200)".
    #[test]
    fn t2_03_eta_senza_frammenti() {
        let mut t = blank_task();
        parse_progress(
            "[download]  45.3% of ~  1.20GiB at  3.41MiB/s ETA 05:12 (frag 12/200)",
            &mut t,
        );
        assert_eq!(t.eta, "05:12", "eta sporca: {:?}", t.eta);
    }

    /// T2.04 [MEDIO] Un titolo con "%" non sporca la percentuale.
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
}
