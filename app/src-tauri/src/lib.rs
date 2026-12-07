//! Arayüz ile çekirdek arasındaki köprü. Dosya yolları yalnızca sistemin dosya
//! seçicisinden veya sürükle-bırakmadan gelir; web tarafı yol belirleyemez.

use pairsend_core::{collect_items, node::Config, Event, Node};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashMap},
    net::SocketAddr,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

const PORT: u16 = 53530;

struct App {
    node: Arc<Node>,
    /// Kullanıcı yanıtı bekleyen pencereler.
    prompts: Mutex<HashMap<u64, oneshot::Sender<bool>>>,
    next_prompt: AtomicU64,
    selected: Mutex<BTreeSet<PathBuf>>,
    /// Elle girilen adresler (ağ cihaz bulmayı engelliyorsa).
    manual: Mutex<HashMap<String, SocketAddr>>,
    manual_file: PathBuf,
}

impl App {
    fn prompt(&self, reply: oneshot::Sender<bool>) -> u64 {
        let key = self.next_prompt.fetch_add(1, Ordering::Relaxed);
        self.prompts.lock().unwrap().insert(key, reply);
        key
    }

    fn addrs(&self, fp: &str) -> Vec<SocketAddr> {
        let mut out: Vec<SocketAddr> =
            self.node.peers.list().into_iter().find(|p| p.fingerprint == fp).map(|p| p.addrs).unwrap_or_default();
        if let Some(a) = self.manual.lock().unwrap().get(fp) {
            out.push(*a);
        }
        out
    }
}

fn to_json(app: &App, event: Event) -> Value {
    match event {
        Event::PairRequest { name, fingerprint, code, incoming, reply } => json!({
            "type": "pair", "prompt": app.prompt(reply), "name": name,
            "fingerprint": fingerprint, "code": code, "incoming": incoming
        }),
        Event::PairEnded { fingerprint, name, error } => {
            json!({ "type": "pairEnded", "fingerprint": fingerprint, "name": name, "error": error })
        }
        Event::Offer { id, from, files, reply } => {
            let total: u64 = files.iter().map(|f| f.size).sum();
            let shown: Vec<Value> = files.iter().take(200).map(|f| json!({ "path": f.path, "size": f.size })).collect();
            json!({ "type": "offer", "prompt": app.prompt(reply), "id": id, "from": from,
                    "count": files.len(), "total": total, "files": shown })
        }
        Event::Progress { id, peer, incoming, file, done, total } => json!({
            "type": "progress", "id": id, "peer": peer, "incoming": incoming,
            "file": file, "done": done, "total": total
        }),
        Event::Finished { id, peer, incoming, files, error } => json!({
            "type": "finished", "id": id, "peer": peer, "incoming": incoming, "files": files, "error": error
        }),
    }
}

#[tauri::command]
fn state(app: State<App>) -> Value {
    let found = app.node.peers.list();
    let trusted = app.node.trust.list();
    let manual = app.manual.lock().unwrap();
    let mut peers: Vec<Value> = trusted
        .iter()
        .map(|t| {
            let online = found.iter().any(|p| p.fingerprint == t.fingerprint);
            // Eşleşmiş cihazın adı kayıttan alınır, ağ duyurusundan değil.
            json!({ "fingerprint": t.fingerprint, "name": t.name, "paired": true,
                    "online": online, "manual": manual.contains_key(&t.fingerprint) })
        })
        .collect();
    peers.extend(found.iter().filter(|p| app.node.trust.name_of(&p.fingerprint).is_none()).map(
        |p| json!({ "fingerprint": p.fingerprint, "name": p.name, "paired": false, "online": true, "manual": false }),
    ));
    let selected: Vec<Value> = app
        .selected
        .lock()
        .unwrap()
        .iter()
        .map(|p| {
            let md = std::fs::metadata(p).ok();
            json!({
                "name": p.file_name().map(|n| n.to_string_lossy()),
                "dir": md.as_ref().is_some_and(|m| m.is_dir()),
                "size": md.map(|m| m.len())
            })
        })
        .collect();
    let ips: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && i.ip().is_ipv4())
        .map(|i| i.ip().to_string())
        .collect();
    json!({
        "name": app.node.name(), "fingerprint": app.node.fingerprint(), "port": app.node.port(),
        "ips": ips, "folder": app.node.download_dir(), "visible": app.node.visible(),
        "peers": peers, "selected": selected
    })
}

#[tauri::command]
fn answer(app: State<App>, prompt: u64, ok: bool) {
    if let Some(reply) = app.prompts.lock().unwrap().remove(&prompt) {
        let _ = reply.send(ok);
    }
}

#[tauri::command]
async fn pair(app: State<'_, App>, fingerprint: String) -> Result<(), String> {
    let addrs = app.addrs(&fingerprint);
    app.node.pair(&addrs).await.map(|_| ()).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn pair_address(app: State<'_, App>, address: String) -> Result<(), String> {
    let a = address.trim();
    let addr: SocketAddr = a
        .parse()
        .or_else(|_| format!("{a}:{PORT}").parse())
        .map_err(|_| "Enter an address like 192.168.1.20".to_string())?;
    let fp = app.node.pair(&[addr]).await.map_err(|e| format!("{e:#}"))?;
    let mut manual = app.manual.lock().unwrap();
    manual.insert(fp, addr);
    let _ = std::fs::write(&app.manual_file, serde_json::to_vec(&*manual).unwrap_or_default());
    Ok(())
}

#[tauri::command]
fn unpair(app: State<App>, fingerprint: String) -> Result<(), String> {
    app.manual.lock().unwrap().remove(&fingerprint);
    app.node.trust.remove(&fingerprint).map_err(|e| e.to_string())
}

#[tauri::command]
async fn pick(handle: AppHandle, app: State<'_, App>, folder: bool) -> Result<(), String> {
    let dialog = handle.dialog().file();
    let picked: Option<Vec<FilePath>> = if folder {
        #[cfg(desktop)]
        {
            dialog.blocking_pick_folders()
        }
        #[cfg(mobile)]
        {
            drop(dialog);
            return Err("Folder selection is not available on phones yet".into());
        }
    } else {
        dialog.blocking_pick_files()
    };
    let mut selected = app.selected.lock().unwrap();
    for f in picked.unwrap_or_default() {
        selected.insert(f.into_path().map_err(|e| e.to_string())?);
    }
    Ok(())
}

#[tauri::command]
fn remove_selected(app: State<App>, index: Option<usize>) {
    let mut selected = app.selected.lock().unwrap();
    match index {
        Some(i) => {
            if let Some(p) = selected.iter().nth(i).cloned() {
                selected.remove(&p);
            }
        }
        None => selected.clear(),
    }
}

#[tauri::command]
async fn send(app: State<'_, App>, fingerprint: String) -> Result<(), String> {
    let roots: Vec<PathBuf> = app.selected.lock().unwrap().iter().cloned().collect();
    if roots.is_empty() {
        return Err("Select the files to send first".into());
    }
    let items = collect_items(&roots).map_err(|e| format!("{e:#}"))?;
    let addrs = app.addrs(&fingerprint);
    app.node.start_send(fingerprint, addrs, items);
    Ok(())
}

#[tauri::command]
fn cancel(app: State<App>, id: u64) {
    app.node.cancel(id)
}

#[tauri::command]
fn set_visible(app: State<App>, visible: bool) {
    app.node.set_visible(visible)
}

#[tauri::command]
fn open_folder(handle: AppHandle, app: State<App>) -> Result<(), String> {
    let dir = app.node.download_dir();
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    handle.opener().open_path(dir.to_string_lossy(), None::<&str>).map_err(|e| e.to_string())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|tauri_app| {
            let paths = tauri_app.path();
            let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
            let config_dir = match env("PAIRSEND_DATA") {
                Some(d) => d,
                None => paths.app_config_dir()?,
            };
            let download_dir = match env("PAIRSEND_DOWNLOADS") {
                Some(d) => d,
                None => paths.download_dir()?.join("PairSend"),
            };
            let name = std::env::var("PAIRSEND_NAME").unwrap_or_else(|_| gethostname::gethostname().to_string_lossy().into_owned());
            let manual_file = config_dir.join("addresses.json");
            let (node, mut events) = tauri::async_runtime::block_on(Node::start(Config {
                config_dir,
                download_dir,
                name,
                port: PORT,
                discovery: true,
            }))?;
            let manual = std::fs::read(&manual_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            tauri_app.manage(App {
                node,
                prompts: Mutex::default(),
                next_prompt: AtomicU64::new(1),
                selected: Mutex::default(),
                manual: Mutex::new(manual),
                manual_file,
            });
            let handle = tauri_app.handle().clone();
            tauri::async_runtime::spawn(async move {
                while let Some(event) = events.recv().await {
                    let value = to_json(&handle.state::<App>(), event);
                    let _ = handle.emit("pairsend", value);
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = event {
                window.state::<App>().selected.lock().unwrap().extend(paths.iter().cloned());
                let _ = window.emit("pairsend", json!({ "type": "dropped" }));
            }
        })
        .invoke_handler(tauri::generate_handler![
            state, answer, pair, pair_address, unpair, pick, remove_selected, send, cancel, set_visible, open_folder
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the application");
}
