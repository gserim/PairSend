//! Arayüz ile çekirdek arasındaki köprü. Dosya yolları yalnızca sistemin dosya
//! seçicisinden veya sürükle-bırakmadan gelir; web tarafı yol belirleyemez.

use pairsend_core::{collect_items, node::Config, Event, Node, SendItem};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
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

/// One entry of the "files to send" list. On phones `source` is a content:// address.
struct Picked {
    source: FilePath,
    name: String,
    size: u64,
    dir: bool,
}

struct App {
    node: Arc<Node>,
    /// Kullanıcı yanıtı bekleyen pencereler.
    prompts: Mutex<HashMap<u64, oneshot::Sender<bool>>>,
    next_prompt: AtomicU64,
    selected: Mutex<Vec<Picked>>,
    /// Elle girilen adresler (ağ cihaz bulmayı engelliyorsa).
    manual: Mutex<HashMap<String, SocketAddr>>,
    manual_file: PathBuf,
}

/// Adds files (paths, or content:// addresses on phones) to the list, once each.
fn add_selected(handle: &AppHandle, sources: impl IntoIterator<Item = FilePath>) {
    let picked: Vec<Picked> = sources.into_iter().map(|s| describe(handle, s)).collect();
    let app = handle.state::<App>();
    let mut selected = app.selected.lock().unwrap();
    for p in picked {
        if !selected.iter().any(|s| s.source.to_string() == p.source.to_string()) {
            selected.push(p);
        }
    }
}

fn describe(handle: &AppHandle, source: FilePath) -> Picked {
    // Only real paths and file:// addresses; content:// has no path.
    let path = match &source {
        FilePath::Path(p) => Some(p.clone()),
        FilePath::Url(u) if u.scheme() == "file" => u.to_file_path().ok(),
        FilePath::Url(_) => None,
    };
    if let Some(path) = path {
        let md = std::fs::metadata(&path).ok();
        return Picked {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            dir: md.as_ref().is_some_and(|m| m.is_dir()),
            size: md.map_or(0, |m| m.len()),
            source: FilePath::Path(path),
        };
    }
    #[cfg(target_os = "android")]
    {
        let name = handle.path().file_name(&source.to_string()).unwrap_or_else(|| "file".into());
        let size = open_content(handle, &source).and_then(|f| Ok(f.metadata()?.len())).unwrap_or(0);
        Picked { name, size, dir: false, source }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Picked { name: source.to_string(), size: 0, dir: false, source }
    }
}

#[cfg(target_os = "android")]
fn open_content(handle: &AppHandle, source: &FilePath) -> std::io::Result<std::fs::File> {
    use tauri_plugin_fs::{FsExt, OpenOptions};
    let mut options = OpenOptions::new();
    options.read(true);
    handle.fs().open(source.clone(), options)
}

#[cfg(target_os = "android")]
fn content_item(handle: &AppHandle, source: &FilePath, name: &str) -> Result<SendItem, String> {
    use pairsend_core::{wire::FileMeta, Source};
    use std::{fs::File, time::UNIX_EPOCH};
    let fail = |e: std::io::Error| format!("could not open: {name}: {e}");
    let mut file = open_content(handle, source).map_err(fail)?;
    let mut md = file.metadata().map_err(fail)?;
    // Some providers (cloud drives) hand out a stream of unknown length: store it first.
    if !md.is_file() {
        let dir = handle.path().app_cache_dir().map_err(|e| e.to_string())?;
        std::fs::create_dir_all(&dir).map_err(fail)?;
        let temp = dir.join("outgoing.tmp");
        let _ = std::fs::remove_file(&temp);
        std::io::copy(&mut file, &mut File::create(&temp).map_err(fail)?).map_err(fail)?;
        file = File::open(&temp).map_err(fail)?;
        // The open handle stays readable after the name is gone.
        std::fs::remove_file(&temp).map_err(fail)?;
        md = file.metadata().map_err(fail)?;
    }
    let mtime = md.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).filter(|s| *s > 0);
    let meta = FileMeta { path: name.replace(['/', '\\'], "_"), size: md.len(), mtime };
    Ok(SendItem { meta, source: Source::File(file) })
}

fn build_items(handle: &AppHandle, selected: &[(FilePath, String)]) -> Result<Vec<SendItem>, String> {
    let mut paths = Vec::new();
    #[allow(unused_mut)]
    let mut items = Vec::new();
    for (source, name) in selected {
        match source {
            FilePath::Path(p) => paths.push(p.clone()),
            #[cfg(target_os = "android")]
            FilePath::Url(_) => items.push(content_item(handle, source, name)?),
            #[cfg(not(target_os = "android"))]
            FilePath::Url(_) => {
                let _ = handle;
                return Err(format!("could not open: {name}"));
            }
        }
    }
    items.extend(collect_items(&paths).map_err(|e| format!("{e:#}"))?);
    Ok(items)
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
        .map(|p| json!({ "name": p.name, "dir": p.dir, "size": p.size }))
        .collect();
    let ips: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback() && i.ip().is_ipv4())
        .map(|i| i.ip().to_string())
        .collect();
    json!({
        "name": app.node.name(), "fingerprint": app.node.fingerprint(), "port": app.node.port(),
        "ips": ips, "folder": app.node.download_dir(), "visible": app.node.visible(), "mobile": cfg!(mobile),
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
    drop(app);
    add_selected(&handle, picked.unwrap_or_default());
    Ok(())
}

#[tauri::command]
fn remove_selected(app: State<App>, index: Option<usize>) {
    let mut selected = app.selected.lock().unwrap();
    match index {
        Some(i) if i < selected.len() => {
            selected.remove(i);
        }
        Some(_) => {}
        None => selected.clear(),
    }
}

#[tauri::command]
async fn send(handle: AppHandle, app: State<'_, App>, fingerprint: String) -> Result<(), String> {
    let selected: Vec<(FilePath, String)> =
        app.selected.lock().unwrap().iter().map(|p| (p.source.clone(), p.name.clone())).collect();
    if selected.is_empty() {
        return Err("Select the files to send first".into());
    }
    let items = build_items(&handle, &selected)?;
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

fn device_name() -> String {
    if let Ok(name) = std::env::var("PAIRSEND_NAME") {
        return name;
    }
    // Phones report "localhost" as their host name; use the model instead.
    #[cfg(target_os = "android")]
    if let Ok(out) = std::process::Command::new("getprop").arg("ro.product.model").output() {
        let model = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !model.is_empty() {
            return model;
        }
    }
    gethostname::gethostname().to_string_lossy().into_owned()
}

/// Where received files go: the "PairSend" folder inside the user's Downloads.
fn default_download_dir(handle: &AppHandle) -> tauri::Result<PathBuf> {
    let dir = handle.path().download_dir()?;
    // Android returns a folder private to the app (…/Android/data/<id>/files/Download),
    // which file managers cannot show. Use the shared Download folder instead.
    #[cfg(target_os = "android")]
    if let Some((storage, _)) = dir.to_string_lossy().split_once("/Android/") {
        return Ok(PathBuf::from(storage).join("Download").join("PairSend"));
    }
    Ok(dir.join("PairSend"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(tauri_plugin_fs::init());
    builder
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
                None => default_download_dir(tauri_app.handle())?,
            };
            let name = device_name();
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
                add_selected(window.app_handle(), paths.iter().cloned().map(FilePath::Path));
                let _ = window.emit("pairsend", json!({ "type": "dropped" }));
            }
        })
        .invoke_handler(tauri::generate_handler![
            state, answer, pair, pair_address, unpair, pick, remove_selected, send, cancel, set_visible, open_folder
        ])
        .run(tauri::generate_context!())
        .expect("failed to start the application");
}
