//! Account temporanei via email (mail.tm): crea identita' usa-e-getta,
//! elenca la posta in arrivo ed estrai i link di verifica.

use serde::Serialize;
use serde_json::{json, Value};
use tauri::Manager;

use crate::engine::MutexLockExt;
use crate::settings::{store_settings, SettingsHolder, TempAccount};

const BASE: &str = "https://api.mail.tm";
const UA: &str = "VideoDownloader/0.3";

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent(UA)
        .build()
        .unwrap_or_default()
}

// LCG: basta per nomi utente/password di mailbox usa-e-getta
fn rng_string(n: usize) -> String {
    let mut x = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ d.as_secs())
        .unwrap_or(987654321)
        | 1;
    let mut s = String::new();
    for _ in 0..n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        s.push((b'a' + (x % 26) as u8) as char);
    }
    s
}

async fn login(address: &str, password: &str) -> Result<String, String> {
    let r = client()
        .post(format!("{BASE}/token"))
        .json(&json!({"address": address, "password": password}))
        .send()
        .await
        .map_err(|e| format!("rete: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("accesso alla mailbox fallito ({})", r.status()));
    }
    let v: Value = r.json().await.map_err(|e| e.to_string())?;
    v.get("token")
        .and_then(|t| t.as_str())
        .map(String::from)
        .ok_or_else(|| "token mancante nella risposta".into())
}

#[derive(Serialize, Clone)]
pub struct TempMsg {
    pub id: String,
    pub from: String,
    pub subject: String,
    pub intro: String,
    pub created: String,
    pub seen: bool,
}

#[derive(Serialize, Clone)]
pub struct TempBody {
    pub text: String,
    pub html: String,
}

fn find_account(app: &tauri::AppHandle, address: &str) -> Result<TempAccount, String> {
    let st = app.state::<SettingsHolder>();
    let s = st.0.lockp();
    s.temp_accounts
        .iter()
        .find(|a| a.address == address)
        .cloned()
        .ok_or_else(|| "account non trovato".into())
}

#[tauri::command]
pub async fn temp_create(app: tauri::AppHandle, label: String) -> Result<String, String> {
    let c = client();
    let v: Value = c
        .get(format!("{BASE}/domains"))
        .send()
        .await
        .map_err(|e| format!("rete: {e}"))?
        .json()
        .await
        .map_err(|e| format!("risposta: {e}"))?;
    let domain = v["hydra:member"][0]["domain"]
        .as_str()
        .ok_or("nessun dominio disponibile dal servizio")?
        .to_string();
    let address = format!("vd{}{}@{}", rng_string(7), rng_string(2), domain);
    let password = format!("{}A!", rng_string(14));
    let r = c
        .post(format!("{BASE}/accounts"))
        .json(&json!({"address": address, "password": password}))
        .send()
        .await
        .map_err(|e| format!("rete: {e}"))?;
    if !r.status().is_success() {
        return Err(format!("creazione mailbox fallita ({})", r.status()));
    }
    login(&address, &password).await?;
    let st = app.state::<SettingsHolder>();
    {
        let mut s = st.0.lockp();
        s.temp_accounts.push(TempAccount {
            label,
            address: address.clone(),
            password,
        });
        store_settings(&app, &s);
    }
    Ok(address)
}

#[tauri::command]
pub async fn temp_remove(app: tauri::AppHandle, address: String) -> Result<(), String> {
    let st = app.state::<SettingsHolder>();
    {
        let mut s = st.0.lockp();
        s.temp_accounts.retain(|a| a.address != address);
        store_settings(&app, &s);
    }
    Ok(())
}

#[tauri::command]
pub async fn temp_refresh(app: tauri::AppHandle, address: String) -> Result<Vec<TempMsg>, String> {
    let acc = find_account(&app, &address)?;
    let token = login(&acc.address, &acc.password).await?;
    let v: Value = client()
        .get(format!("{BASE}/messages?page=1"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| format!("rete: {e}"))?
        .json()
        .await
        .map_err(|e| format!("risposta: {e}"))?;
    let mut out = Vec::new();
    if let Some(items) = v["hydra:member"].as_array() {
        for m in items {
            out.push(TempMsg {
                id: m["id"].as_str().unwrap_or("").to_string(),
                from: m["from"]["address"].as_str().unwrap_or("").to_string(),
                subject: m["subject"].as_str().unwrap_or("").to_string(),
                intro: m["intro"].as_str().unwrap_or("").to_string(),
                created: m["createdAt"].as_str().unwrap_or("").to_string(),
                seen: m["seen"].as_bool().unwrap_or(false),
            });
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn temp_read(app: tauri::AppHandle, address: String, id: String) -> Result<TempBody, String> {
    let acc = find_account(&app, &address)?;
    if id.is_empty() {
        return Err("id messaggio mancante".into());
    }
    let token = login(&acc.address, &acc.password).await?;
    let v: Value = client()
        .get(format!("{BASE}/messages/{id}"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .map_err(|e| format!("rete: {e}"))?
        .json()
        .await
        .map_err(|e| format!("risposta: {e}"))?;
    let html = v["html"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default();
    Ok(TempBody {
        text: v["text"].as_str().unwrap_or("").to_string(),
        html,
    })
}

// Restituisce None se il repo non ha release pubbliche (repo privato) o la
// rete non risponde; Some(tag) quando esiste una release piu' recente possibile.
#[derive(Serialize, Clone)]
pub struct UpdateInfo {
    pub current: String,
    pub latest: Option<String>,
}

#[tauri::command]
pub async fn check_updates() -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let r = client()
        .get("https://api.github.com/repos/EdoardoMaglio/VideoDownloader/releases/latest")
        .header("Accept", "application/vnd.github+json")
        // GitHub API esige uno User-Agent: dal Cargo.toml, unica fonte della versione
        .header(
            "User-Agent",
            format!("VideoDownloader/{}", env!("CARGO_PKG_VERSION")),
        )
        .timeout(std::time::Duration::from_secs(10))
        .send()
        .await;
    Ok(match r {
        Ok(resp) if resp.status().is_success() => {
            let v: Value = resp.json().await.map_err(|e| e.to_string())?;
            UpdateInfo {
                current,
                latest: v["tag_name"].as_str().map(String::from),
            }
        }
        _ => UpdateInfo { current, latest: None },
    })
}
