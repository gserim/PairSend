//! Arayüz ile çekirdek arasındaki köprü. Dosya yolları yalnızca sistemin dosya
//! seçicisinden veya sürükle-bırakmadan gelir; web tarafı yol belirleyemez.

#[cfg(desktop)]
mod desktop;
mod history;
mod settings;

use history::History;
use pairsend_core::{
    collect_items,
    node::{code_choices, Config},
    paths::is_program,
    Event, Node, SendItem,
};
use serde_json::{json, Value};
use settings::Settings;
use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, WindowEvent};
use tauri_plugin_dialog::{DialogExt, FilePath};
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

const PROJECT_URL: &str = "https://github.com/gserim/PairSend";
/// How long new devices may ask to pair after the user allows it.
const PAIRING_WINDOW: Duration = Duration::from_secs(180);

/// A question on screen. For an incoming pairing, `code` must be picked correctly.
struct Prompt {
    reply: oneshot::Sender<bool>,
    code: Option<String>,
}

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
    prompts: Mutex<HashMap<u64, Prompt>>,
    next_prompt: AtomicU64,
    selected: Mutex<Vec<Picked>>,
    /// Elle girilen adresler (ağ cihaz bulmayı engelliyorsa).
    manual: Mutex<HashMap<String, SocketAddr>>,
    manual_file: PathBuf,
    settings: Mutex<Settings>,
    settings_file: PathBuf,
    history: History,
    /// Used when no name or folder has been chosen in the settings.
    default_name: String,
    default_dir: PathBuf,
    /// Menu texts in the interface's language: "open" and "quit".
    #[cfg(desktop)]
    tray_labels: Mutex<(String, String)>,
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
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let temp = dir.join(format!("outgoing-{}.tmp", NEXT.fetch_add(1, Ordering::Relaxed)));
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
    /// Changes the settings and writes them to disk.
    fn edit<T>(&self, change: impl FnOnce(&mut Settings) -> Result<T, String>) -> Result<T, String> {
        let mut current = self.settings.lock().unwrap();
        let mut next = current.clone();
        let out = change(&mut next)?;
        next.save(&self.settings_file).map_err(|e| format!("could not save the settings: {e}"))?;
        *current = next;
        Ok(out)
    }

    fn prompt(&self, reply: oneshot::Sender<bool>, code: Option<String>) -> u64 {
        let key = self.next_prompt.fetch_add(1, Ordering::Relaxed);
        self.prompts.lock().unwrap().insert(key, Prompt { reply, code });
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
        // The side that was asked gets three codes and not the answer.
        Event::PairRequest { name, fingerprint, code, incoming: true, reply } => json!({
            "type": "pair", "choices": code_choices(&code), "prompt": app.prompt(reply, Some(code)),
            "name": name, "fingerprint": fingerprint, "incoming": true
        }),
        Event::PairRequest { name, fingerprint, code, incoming: false, reply } => json!({
            "type": "pair", "prompt": app.prompt(reply, None), "name": name,
            "fingerprint": fingerprint, "code": code, "incoming": false
        }),
        Event::PairEnded { fingerprint, name, error } => {
            json!({ "type": "pairEnded", "fingerprint": fingerprint, "name": name, "error": error })
        }
        Event::Offer { id, from, files, reply, .. } => {
            let total: u64 = files.iter().map(|f| f.size).sum();
            // Programs first, so that none can hide below the end of the list.
            let mut order: Vec<_> = files.iter().map(|f| (is_program(&f.path), f)).collect();
            order.sort_by_key(|(program, _)| !program);
            let programs = order.iter().filter(|(program, _)| *program).count();
            let shown: Vec<Value> = order
                .iter()
                .take(200)
                .map(|(program, f)| json!({ "path": f.path, "size": f.size, "program": program }))
                .collect();
            json!({ "type": "offer", "prompt": app.prompt(reply, None), "id": id, "from": from,
                    "count": files.len(), "total": total, "files": shown, "programs": programs })
        }
        Event::Progress { id, peer, incoming, file, done, total } => json!({
            "type": "progress", "id": id, "peer": peer, "incoming": incoming,
            "file": file, "done": done, "total": total
        }),
        // Recorded in the history before it gets here.
        Event::Saved { .. } => Value::Null,
        Event::Finished { id, peer, incoming, files, error } => json!({
            "type": "finished", "id": id, "peer": peer, "incoming": incoming, "files": files, "error": error
        }),
    }
}

/// Handles what needs no window, and turns the rest into messages for it.
fn forward(handle: &AppHandle, event: Event) {
    let app = handle.state::<App>();
    let value = match event {
        Event::Saved { path, size, from, .. } => {
            if app.settings.lock().unwrap().save_history {
                app.history.add(path, size, from);
            }
            return;
        }
        // Quick save: only for paired devices (others never get this far), and only
        // for pictures, media, documents and archives. Anything else is asked about.
        Event::Offer { from, fingerprint, files, reply, .. }
            if app.settings.lock().unwrap().auto_accepts(&fingerprint)
                && files.iter().all(|f| history::safe_to_open(Path::new(&f.path))) =>
        {
            let _ = reply.send(true);
            json!({ "type": "autoAccepted", "from": from, "count": files.len() })
        }
        other => {
            #[cfg(desktop)]
            if matches!(other, Event::Offer { .. } | Event::PairRequest { .. }) {
                desktop::surface(handle);
            }
            to_json(&app, other)
        }
    };
    let _ = handle.emit("pairsend", value);
}

#[tauri::command]
fn state(handle: AppHandle, app: State<App>) -> Value {
    let found = app.node.peers.list();
    let trusted = app.node.trust.list();
    let manual = app.manual.lock().unwrap();
    let settings = app.settings.lock().unwrap().clone();
    let mut peers: Vec<Value> = trusted
        .iter()
        .map(|t| {
            let online = found.iter().any(|p| p.fingerprint == t.fingerprint);
            // Eşleşmiş cihazın adı kayıttan alınır, ağ duyurusundan değil.
            json!({ "fingerprint": t.fingerprint, "name": t.name, "paired": true,
                    "online": online, "manual": manual.contains_key(&t.fingerprint),
                    "favorite": settings.favorites.contains(&t.fingerprint) })
        })
        .collect();
    // New devices appear only while they are open for pairing (they announce a name).
    peers.extend(found.iter().filter(|p| !p.name.is_empty() && app.node.trust.name_of(&p.fingerprint).is_none()).map(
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
    #[cfg(desktop)]
    let autostart = desktop::autostart(&handle);
    #[cfg(mobile)]
    let autostart = false;
    json!({
        "name": app.node.name(), "fingerprint": app.node.fingerprint(), "port": app.node.port(),
        "ips": ips, "folder": app.node.download_dir(), "visible": app.node.visible(),
        "running": app.node.running(), "mobile": cfg!(mobile), "autostart": autostart,
        "pairingSeconds": app.node.pairing_seconds(),
        "version": handle.package_info().version.to_string(),
        "settings": settings, "peers": peers, "selected": selected
    })
}

#[tauri::command]
async fn set(handle: AppHandle, app: State<'_, App>, key: String, value: Value) -> Result<(), String> {
    if key == "autostart" {
        #[cfg(desktop)]
        return desktop::set_autostart(&handle, value.as_bool().ok_or("invalid value")?);
        #[cfg(mobile)]
        return Err("invalid value".into());
    }
    app.edit(|s| s.set(&key, value))?;
    match key.as_str() {
        "deviceName" => {
            let name = app.settings.lock().unwrap().device_name.clone();
            app.node.set_name(name.as_deref().unwrap_or(&app.default_name));
        }
        "port" if app.node.running() => {
            let port = app.settings.lock().unwrap().port;
            app.node.start_server(port).await.map_err(|e| format!("{e:#}"))?;
        }
        #[cfg(desktop)]
        "alwaysOnTop" | "theme" => desktop::apply_window(&handle),
        #[cfg(desktop)]
        "closeToTray" => on_main(&handle, desktop::update_tray).await.inspect_err(|_| {
            let _ = app.edit(|s| s.set("closeToTray", Value::Bool(false)));
        })?,
        _ => {}
    }
    let _ = handle;
    Ok(())
}

/// Tray icons may only be touched from the main thread.
#[cfg(desktop)]
async fn on_main(handle: &AppHandle, work: fn(&AppHandle) -> Result<(), String>) -> Result<(), String> {
    let (done, result) = oneshot::channel();
    let h = handle.clone();
    handle.run_on_main_thread(move || drop(done.send(work(&h)))).map_err(|e| e.to_string())?;
    result.await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn tray_labels(handle: AppHandle, open: String, quit: String) -> Result<(), String> {
    #[cfg(desktop)]
    {
        *handle.state::<App>().tray_labels.lock().unwrap() = (open, quit);
        on_main(&handle, desktop::update_tray).await?;
    }
    #[cfg(mobile)]
    let _ = (handle, open, quit);
    Ok(())
}

#[tauri::command]
fn favorite(app: State<App>, fingerprint: String, on: bool) -> Result<(), String> {
    if on && app.node.trust.name_of(&fingerprint).is_none() {
        return Err("not paired with this device".into());
    }
    app.edit(|s| {
        if on {
            s.favorites.insert(fingerprint);
        } else {
            s.favorites.remove(&fingerprint);
        }
        Ok(())
    })
}

#[tauri::command]
async fn choose_folder(handle: AppHandle, app: State<'_, App>) -> Result<(), String> {
    #[cfg(desktop)]
    {
        let Some(picked) = handle.dialog().file().blocking_pick_folder() else { return Ok(()) };
        let dir = picked.into_path().map_err(|e| e.to_string())?;
        app.edit(|s| {
            s.download_dir = Some(dir.clone());
            Ok(())
        })?;
        app.node.set_download_dir(dir);
        Ok(())
    }
    #[cfg(mobile)]
    {
        let _ = (handle, app);
        Err("Folder selection is not available on phones yet".into())
    }
}

#[tauri::command]
fn reset_folder(app: State<App>) -> Result<(), String> {
    app.edit(|s| {
        s.download_dir = None;
        Ok(())
    })?;
    app.node.set_download_dir(app.default_dir.clone());
    Ok(())
}

/// `on`: (re)start receiving. Otherwise close the port.
#[tauri::command]
async fn server(app: State<'_, App>, on: bool) -> Result<(), String> {
    if on {
        let port = app.settings.lock().unwrap().port;
        app.node.start_server(port).await.map_err(|e| format!("{e:#}"))
    } else {
        app.node.stop_server().await;
        Ok(())
    }
}

#[tauri::command]
fn history(app: State<App>) -> Value {
    app.history
        .entries()
        .into_iter()
        .map(|e| {
            json!({ "id": e.id, "name": e.path.file_name().map(|n| n.to_string_lossy().into_owned()),
                    "size": e.size, "from": e.from, "time": e.time, "thumb": e.thumb,
                    "exists": e.path.is_file(), "canOpen": history::safe_to_open(&e.path) })
        })
        .collect()
}

/// `reveal`: show in the folder instead of opening. The interface names a record,
/// never a path.
#[tauri::command]
fn history_open(handle: AppHandle, app: State<App>, id: u64, reveal: bool) -> Result<(), String> {
    let path = app.history.path_of(id).filter(|p| p.is_file()).ok_or("The file is no longer there")?;
    #[cfg(desktop)]
    {
        let result = if reveal || !history::safe_to_open(&path) {
            handle.opener().reveal_item_in_dir(&path)
        } else {
            handle.opener().open_path(path.to_string_lossy(), None::<&str>)
        };
        result.map_err(|e| e.to_string())
    }
    #[cfg(mobile)]
    {
        let _ = (handle, path, reveal);
        Err("Open the file from the phone's Files app".into())
    }
}

#[tauri::command]
fn history_remove(app: State<App>, id: Option<u64>) {
    app.history.remove(id)
}

#[tauri::command]
fn open_project(handle: AppHandle) -> Result<(), String> {
    handle.opener().open_url(PROJECT_URL, None::<&str>).map_err(|e| e.to_string())
}

/// `code`: the one picked for an incoming pairing; a wrong pick refuses it.
#[tauri::command]
fn answer(app: State<App>, prompt: u64, ok: bool, code: Option<String>) {
    if let Some(p) = app.prompts.lock().unwrap().remove(&prompt) {
        let ok = ok && (p.code.is_none() || p.code == code);
        let _ = p.reply.send(ok);
    }
}

#[tauri::command]
fn allow_pairing(app: State<App>, on: bool) {
    if on {
        app.node.allow_pairing(PAIRING_WINDOW);
    } else {
        app.node.close_pairing();
    }
}

#[tauri::command]
async fn pair(app: State<'_, App>, fingerprint: String) -> Result<(), String> {
    let addrs = app.addrs(&fingerprint);
    app.node.pair(&addrs, Some(&fingerprint)).await.map(|_| ()).map_err(|e| format!("{e:#}"))
}

#[tauri::command]
async fn pair_address(app: State<'_, App>, address: String) -> Result<(), String> {
    let a = address.trim();
    let addr: SocketAddr = a
        .parse()
        .or_else(|_| format!("{a}:{}", settings::DEFAULT_PORT).parse())
        .map_err(|_| "Enter an address like 192.168.1.20".to_string())?;
    let fp = app.node.pair(&[addr], None).await.map_err(|e| format!("{e:#}"))?;
    let mut manual = app.manual.lock().unwrap();
    manual.insert(fp, addr);
    let _ = std::fs::write(&app.manual_file, serde_json::to_vec(&*manual).unwrap_or_default());
    Ok(())
}

#[tauri::command]
fn unpair(app: State<App>, fingerprint: String) -> Result<(), String> {
    app.manual.lock().unwrap().remove(&fingerprint);
    // Pairing again must not bring back automatic acceptance.
    app.edit(|s| {
        s.favorites.remove(&fingerprint);
        Ok(())
    })?;
    app.node.unpair(&fingerprint).map_err(|e| format!("{e:#}"))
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
fn set_visible(app: State<App>, visible: bool) -> Result<(), String> {
    app.node.set_visible(visible);
    app.edit(|s| {
        s.visible = visible;
        Ok(())
    })
}

#[tauri::command]
fn open_folder(handle: AppHandle, app: State<App>) -> Result<(), String> {
    let dir = app.node.download_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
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

/// Where received files go unless the user picks another folder: Downloads.
fn default_download_dir(handle: &AppHandle) -> tauri::Result<PathBuf> {
    // Linux systems without user folders configured report none.
    let dir = match handle.path().download_dir() {
        Ok(dir) => dir,
        Err(_) => handle.path().home_dir()?.join("Downloads"),
    };
    // Android returns a folder private to the app (…/Android/data/<id>/files/Download),
    // which file managers cannot show. Use the shared Download folder instead.
    #[cfg(target_os = "android")]
    if let Some((storage, _)) = dir.to_string_lossy().split_once("/Android/") {
        return Ok(PathBuf::from(storage).join("Download"));
    }
    Ok(dir)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    // A second start (from the menu while hidden in the tray) shows the running one.
    // Test setups with their own data folder may run side by side.
    #[cfg(desktop)]
    let builder = if std::env::var_os("PAIRSEND_DATA").is_none() {
        builder.plugin(tauri_plugin_single_instance::init(|handle, _, _| desktop::show_window(handle)))
    } else {
        builder
    };
    #[cfg(desktop)]
    let builder = builder.plugin(tauri_plugin_autostart::init(
        tauri_plugin_autostart::MacosLauncher::LaunchAgent,
        Some(vec![desktop::AUTOSTART_ARG]),
    ));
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
            let default_dir = match env("PAIRSEND_DOWNLOADS") {
                Some(d) => d,
                None => default_download_dir(tauri_app.handle())?,
            };
            let default_name = device_name();
            let settings_file = config_dir.join("settings.json");
            let settings = Settings::load(&settings_file);
            let manual_file = config_dir.join("addresses.json");
            let changed = tauri_app.handle().clone();
            let history = History::open(config_dir.join("history.json"), move || {
                let _ = changed.emit("pairsend", json!({ "type": "history" }));
            });
            let (node, mut events) = tauri::async_runtime::block_on(Node::start(Config {
                config_dir,
                download_dir: settings.download_dir.clone().unwrap_or_else(|| default_dir.clone()),
                name: settings.device_name.clone().unwrap_or_else(|| default_name.clone()),
                port: settings.port,
                discovery: true,
            }))?;
            node.set_visible(settings.visible);
            let manual = std::fs::read(&manual_file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            tauri_app.manage(App {
                node,
                prompts: Mutex::default(),
                next_prompt: AtomicU64::new(1),
                selected: Mutex::default(),
                manual: Mutex::new(manual),
                manual_file,
                settings: Mutex::new(settings),
                settings_file,
                history,
                default_name,
                default_dir,
                #[cfg(desktop)]
                tray_labels: Mutex::new(("Open PairSend".into(), "Quit".into())),
            });
            let handle = tauri_app.handle().clone();
            #[cfg(desktop)]
            {
                if let Err(e) = desktop::update_tray(&handle) {
                    eprintln!("tray icon: {e}");
                }
                desktop::apply_window(&handle);
                if std::env::args().any(|a| a == desktop::AUTOSTART_ARG) {
                    if let Some(w) = handle.get_webview_window("main") {
                        let _ = if desktop::has_tray(&handle) { w.hide() } else { w.minimize() };
                    }
                }
            }
            tauri::async_runtime::spawn(async move {
                while let Some(event) = events.recv().await {
                    forward(&handle, event);
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) => {
                add_selected(window.app_handle(), paths.iter().cloned().map(FilePath::Path));
                let _ = window.emit("pairsend", json!({ "type": "dropped" }));
            }
            #[cfg(desktop)]
            WindowEvent::CloseRequested { api, .. } => {
                let handle = window.app_handle();
                if handle.state::<App>().settings.lock().unwrap().close_to_tray && desktop::has_tray(handle) {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            state, answer, allow_pairing, pair, pair_address, unpair, pick, remove_selected, send, cancel, set_visible, open_folder,
            set, tray_labels, favorite, choose_folder, reset_folder, server, history, history_open, history_remove,
            open_project
        ])
        .build(tauri::generate_context!())
        .expect("failed to start the application")
        .run(|_handle, _event| {
            // macOS: clicking the Dock icon brings a hidden window back.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = _event {
                desktop::show_window(_handle);
            }
        });
}
