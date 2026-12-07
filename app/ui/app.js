"use strict";
// Ağdan gelen her metin yalnızca textContent ile yazılır (innerHTML kullanılmaz).
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

function el(tag, props = {}, ...children) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

function size(bytes) {
  if (bytes == null) return "";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (bytes >= 1024 && i < units.length - 1) { bytes /= 1024; i++; }
  return `${bytes.toLocaleString(lang === "tr" ? "tr-TR" : "en-US", { maximumFractionDigits: i ? 1 : 0 })} ${units[i]}`;
}

let toastTimer;
function toast(text) {
  $("toast").textContent = text;
  $("toast").hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($("toast").hidden = true), 5000);
}

async function call(command, args) {
  try { await invoke(command, args); }
  catch (e) { toast(errorText(e)); }
  await refresh(true);
}

// ── Görünüm ──
const darkScheme = matchMedia("(prefers-color-scheme: dark)");
let s = null; // son durum

function applyLook() {
  const root = document.documentElement;
  const theme = s.settings.theme;
  root.dataset.theme = theme === "system" ? (darkScheme.matches ? "dark" : "light") : theme;
  root.dataset.color = s.settings.color;
  root.dataset.animations = s.settings.animations ? "on" : "off";
}
darkScheme.addEventListener("change", () => s && applyLook());

let appliedLanguage = null;
function applyLanguage() {
  if (s.settings.language === appliedLanguage) return;
  appliedLanguage = s.settings.language;
  setLanguage(appliedLanguage);
  for (const [id, key] of [["back", "back"], ["serverRestart", "restart"], ["serverStop", "stop"]]) {
    $(id).title = t(key);
    $(id).setAttribute("aria-label", t(key));
  }
  rows.forEach(paintRow);
  showView();
  invoke("tray_labels", { open: t("trayOpen"), quit: t("trayQuit") }).catch((e) => console.warn(e));
}

// Liste yalnızca değişince yeniden çizilir; yoksa tıklamalar kaybolur.
let last = "";
async function refresh(force) {
  const next = await invoke("state");
  // The countdown is painted on its own, so that it does not redraw the lists.
  const snapshot = JSON.stringify({ ...next, pairingSeconds: next.pairingSeconds > 0 });
  if (snapshot === last && !force) {
    s.pairingSeconds = next.pairingSeconds;
    paintPairing();
    return;
  }
  last = snapshot;
  s = next;
  applyLook();
  applyLanguage();
  document.body.classList.toggle("mobile", s.mobile);
  paintHome();
  paintSettings();
}

function paintPairing() {
  const left = s.pairingSeconds;
  $("pairingToggle").textContent = t(left ? "pairingClose" : "pairingOpen");
  $("pairingToggle").disabled = !s.running;
  const time = `${Math.floor(left / 60)}:${String(left % 60).padStart(2, "0")}`;
  $("pairingHint").textContent = left ? t("pairingOn", { time }) : t("pairingOff");
}

function paintHome() {
  paintPairing();
  $("name").textContent = s.name;
  // Phones have no folder picker, drag and drop, or "open folder".
  $("addFolder").hidden = $("openFolder").hidden = s.mobile;
  $("phoneHint").hidden = !s.mobile;
  $("drop").textContent = t(s.mobile ? "dropPhone" : "drop");
  $("myaddr").textContent = s.ips.map((ip) => (s.port === 53530 ? ip : `${ip}:${s.port}`)).join(", ") || t("noNetwork");

  $("stopped").hidden = s.running;
  $("quickNotice").hidden = !s.settings.quickSave && !s.settings.quickSaveFavorites;
  $("quickText").textContent = t(s.settings.quickSave ? "quickOnAll" : "quickOnFavorites");

  $("selected").replaceChildren(...s.selected.map((f, index) =>
    el("li", { className: "item" },
      el("span", { className: "grow", textContent: f.dir ? `📁 ${f.name}` : f.name }),
      el("span", { className: "muted", textContent: f.dir ? t("folder") : size(f.size) }),
      el("button", { className: "link", textContent: t("remove"), onclick: () => call("remove_selected", { index }) }))));
  $("clear").hidden = s.selected.length === 0;
  $("drop").hidden = s.selected.length > 0;

  $("nopeers").hidden = s.peers.length > 0;
  $("peers").replaceChildren(...s.peers.map((p) => {
    const reachable = p.online || p.manual;
    const status = p.paired ? t(p.online ? "pairedOnline" : p.manual ? "pairedManual" : "pairedOffline")
      : t("unpaired", { id: p.fingerprint.slice(0, 8) });
    const args = { fingerprint: p.fingerprint };
    const row = el("li", { className: "item" },
      el("span", { className: "grow" }, el("b", { textContent: p.name }), el("div", { className: "muted", textContent: status })));
    if (p.paired) {
      const star = el("button", {
        className: "icon star", textContent: p.favorite ? "★" : "☆", title: t("favorite"),
        onclick: () => call("favorite", { ...args, on: !p.favorite }),
      });
      star.setAttribute("aria-pressed", p.favorite);
      star.setAttribute("aria-label", t("favorite"));
      row.append(
        star,
        el("button", { className: "link", textContent: t("unpair"), onclick: () => call("unpair", args) }),
        el("button", { className: "primary", textContent: t("send"), disabled: !reachable || !s.selected.length, onclick: () => call("send", args) }));
    } else {
      row.append(el("button", { textContent: t("pair"), onclick: () => call("pair", args) }));
    }
    return row;
  }));
}

function paintSettings() {
  for (const input of document.querySelectorAll("[data-key]")) {
    const key = input.dataset.key;
    const value = key === "autostart" ? s.autostart
      : key === "deviceName" ? s.name
      : s.settings[key];
    if (input.type === "checkbox") input.checked = value;
    // Yazılmakta olan kutunun üzerine yazma.
    else if (input !== document.activeElement) input.value = value;
  }
  $("visible").checked = s.visible;
  $("fp").textContent = s.fingerprint;
  $("folderPath").textContent = s.folder;
  $("resetFolder").hidden = !s.settings.downloadDir;
  $("serverState").textContent = s.running ? t("running", { port: s.port }) : t("stoppedState");
  $("serverStop").disabled = !s.running;
  $("historyOff").hidden = s.settings.saveHistory;
}

for (const input of document.querySelectorAll("[data-key]")) {
  input.addEventListener("change", () => {
    const value = input.type === "checkbox" ? input.checked
      : input.type === "number" ? Number(input.value)
      : input.value;
    input.blur();
    call("set", { key: input.dataset.key, value });
  });
}

// ── Sayfalar (adres çubuğundaki #… sayesinde telefonun geri tuşu da çalışır) ──
const VIEWS = { "": "home", "#history": "history", "#settings": "settings" };
let view = "home";

function showView() {
  view = VIEWS[location.hash] || "home";
  for (const name of Object.values(VIEWS)) $(`view-${name}`).hidden = name !== view;
  const home = view === "home";
  $("back").hidden = home;
  $("subtitle").hidden = $("nav").hidden = !home;
  $("title").textContent = home ? "PairSend" : t(view);
  $("menu").hidden = true;
  if (view === "history") loadHistory();
}
addEventListener("hashchange", () => { showView(); scrollTo(0, 0); });

$("goHistory").onclick = () => (location.hash = "history");
$("goSettings").onclick = () => (location.hash = "settings");
$("back").onclick = () => history.back();

// ── Geçmiş ──
let entries = [];

async function loadHistory() {
  entries = await invoke("history");
  paintHistory();
}

function paintHistory() {
  $("historyEmpty").hidden = entries.length > 0;
  $("clearHistory").hidden = entries.length === 0;
  const locale = lang === "tr" ? "tr-TR" : "en-US";
  $("entries").replaceChildren(...entries.map((e) => {
    const name = e.name || "?";
    const picture = e.thumb ? el("img", { src: e.thumb, alt: "" })
      : el("span", { className: "kind", textContent: name.includes(".") ? name.split(".").pop().slice(0, 4) : "·" });
    const when = new Date(e.time * 1000).toLocaleString(locale, { dateStyle: "short", timeStyle: "short" });
    const details = [when, size(e.size), e.from, ...(e.exists ? [] : [t("fileGone")])].join(" · ");
    const open = el("button", {
      className: "open",
      onclick: () => (s.mobile ? undefined : openEntry(e, false)),
    }, picture, el("span", { className: "grow" }, el("div", { textContent: name }), el("div", { className: "muted", textContent: details })));
    const more = el("button", { className: "icon", textContent: "⋮", title: t("more_actions"), onclick: (ev) => showMenu(ev, e) });
    more.setAttribute("aria-label", t("more_actions"));
    return el("li", { className: e.exists ? "entry" : "entry gone" }, open, more);
  }));
}

function openEntry(e, reveal) {
  call("history_open", { id: e.id, reveal });
}

function showMenu(ev, e) {
  ev.stopPropagation();
  const item = (key, action) => el("button", { textContent: t(key), onclick: () => { $("menu").hidden = true; action(); } });
  const actions = [];
  if (!s.mobile && e.exists) {
    if (e.canOpen) actions.push(item("openFile", () => openEntry(e, false)));
    actions.push(item("showInFolder", () => openEntry(e, true)));
  }
  actions.push(item("removeEntry", async () => { await call("history_remove", { id: e.id }); loadHistory(); }));
  $("menu").replaceChildren(...actions);
  $("menu").hidden = false;
  const button = ev.currentTarget.getBoundingClientRect();
  const menu = $("menu").getBoundingClientRect();
  $("menu").style.left = `${Math.max(8, button.right - menu.width)}px`;
  $("menu").style.top = `${button.bottom + menu.height > innerHeight ? button.top - menu.height : button.bottom}px`;
}
document.addEventListener("click", () => ($("menu").hidden = true));
addEventListener("scroll", () => ($("menu").hidden = true));

// ── Bilgi pencereleri ──
function sheet(title, body, buttons = []) {
  $("sTitle").textContent = title;
  $("sBody").replaceChildren(...body);
  $("sButtons").replaceChildren(
    el("button", { textContent: t("close"), onclick: () => $("sheet").close() }),
    ...buttons);
  $("sheet").showModal();
}

$("goInfo").onclick = async () => {
  await refresh();
  const pairs = [
    [t("deviceName"), s.name],
    [t("address"), s.ips.join(", ") || t("noNetwork")],
    [t("port"), s.running ? String(s.port) : t("stoppedState")],
    [t("identity"), s.fingerprint.slice(0, 16)],
  ];
  sheet(t("info"), [el("dl", {}, ...pairs.flatMap(([k, v]) => [el("dt", { textContent: k }), el("dd", { textContent: v })]))]);
};
$("aboutOpen").onclick = () => sheet(t("about"), [el("p", { textContent: t("aboutText", { version: s.version }) })],
  [el("button", { className: "primary", textContent: "GitHub", onclick: () => call("open_project") })]);
$("privacyOpen").onclick = () => sheet(t("privacy"), [el("p", { textContent: t("privacyText") })]);
$("clearHistory").onclick = () => sheet(t("clearHistory"), [el("p", { textContent: t("clearHistoryText") })],
  [el("button", {
    className: "primary", textContent: t("clearHistory"),
    onclick: async () => { $("sheet").close(); await call("history_remove", { id: null }); loadHistory(); },
  })]);

// ── Onay pencereleri (sırayla gösterilir) ──
const queue = [];
let current = null;

function showNext() {
  if (current || !queue.length) return;
  current = queue.shift();
  const e = current;
  const pairing = e.type === "pair";
  const pick = pairing && e.incoming;
  $("pTitle").textContent = t(pairing ? "pairTitle" : "offerTitle");
  $("pText").textContent = pairing
    ? t(pick ? "pairPick" : "pairShow", { name: e.name })
    : t("offerText", { from: e.from, count: e.count, total: size(e.total) });
  $("pCode").textContent = pairing && !pick ? e.code : "";
  $("pChoices").replaceChildren(...(pick ? e.choices.map((code) =>
    el("button", { textContent: code, onclick: () => respond(true, code) })) : []));
  $("pWarn").hidden = pairing || !e.programs;
  if (!$("pWarn").hidden) $("pWarn").textContent = t("programWarning", { n: e.programs });
  $("pFiles").replaceChildren(...(pairing ? [] : e.files.map((f) =>
    el("li", { className: f.program ? "program" : "", textContent: `${f.path} — ${size(f.size)}` }))));
  if (!pairing && e.count > e.files.length) $("pFiles").append(el("li", { textContent: t("more", { n: e.count - e.files.length }) }));
  $("pYes").hidden = pick;
  $("pYes").textContent = t(pairing ? "codeSelected" : "accept");
  $("pNo").disabled = false;
  holdBack();
  $("sheet").close();
  $("prompt").showModal();
  // Yanlışlıkla Enter'a basmak onaylamasın.
  $("pNo").focus();
}

// A question that appears under a finger or a double click must not be accepted
// by accident: approving becomes possible after a moment.
let holdTimer;
function holdBack() {
  const buttons = [$("pYes"), ...$("pChoices").children];
  buttons.forEach((b) => (b.disabled = true));
  clearTimeout(holdTimer);
  holdTimer = setTimeout(() => buttons.forEach((b) => (b.disabled = false)), 1200);
}

function closeCurrent() {
  $("prompt").close();
  current = null;
  showNext();
}

function respond(ok, code = null) {
  invoke("answer", { prompt: current.prompt, ok, code });
  closeCurrent();
}
$("pYes").onclick = () => respond(true);
$("pNo").onclick = () => respond(false);
$("prompt").addEventListener("cancel", (ev) => { ev.preventDefault(); respond(false); });

function dismiss(match) {
  for (let i = queue.length - 1; i >= 0; i--) if (match(queue[i])) queue.splice(i, 1);
  if (current && match(current)) closeCurrent();
}

// ── Aktarım satırları ──
const rows = new Map();

// Her satır son olayını saklar; böylece dil değişince yeniden yazılabilir.
function paintRow(row) {
  const e = row.event;
  const finished = e.type === "finished";
  row.title.textContent = `${t(e.incoming ? "incoming" : "outgoing")} · ${e.peer}`;
  row.stop.textContent = t("cancel");
  row.stop.hidden = row.bar.hidden = finished;
  row.info.className = !finished ? "muted" : e.error ? "bad" : "ok";
  if (finished) {
    row.info.textContent = e.error ? t("failed", { error: errorText(e.error) }) : t("done", { files: e.files });
  } else {
    row.bar.value = e.total ? e.done / e.total : 1;
    row.info.textContent = e.file === "" ? t("waitingAccept") : `${size(e.done)} / ${size(e.total)} · ${e.file}`;
  }
}

function updateRow(e) {
  let row = rows.get(e.id);
  if (!row) {
    row = {
      title: el("b"),
      info: el("div"),
      bar: el("progress", { max: 1, value: 0 }),
      stop: el("button", { className: "link", onclick: () => call("cancel", { id: e.id }) }),
    };
    row.item = el("li", { className: "item" }, el("span", { className: "grow" }, row.title, row.info), row.stop, row.bar);
    $("transfers").prepend(row.item);
    $("transfersBox").hidden = false;
    rows.set(e.id, row);
  }
  row.event = e;
  paintRow(row);
}

function removeRow(id) {
  rows.get(id)?.item.remove();
  rows.delete(id);
  $("transfersBox").hidden = rows.size === 0;
}

listen("pairsend", ({ payload: e }) => {
  if (e.type === "pair" || e.type === "offer") {
    queue.push(e);
    showNext();
  } else if (e.type === "pairEnded") {
    dismiss((p) => p.type === "pair" && p.fingerprint === e.fingerprint);
    toast(e.error ? t("pairFailed", { error: errorText(e.error) }) : t("pairedWith", { name: e.name }));
  } else if (e.type === "progress") {
    updateRow(e);
  } else if (e.type === "finished") {
    dismiss((p) => p.type === "offer" && p.id === e.id);
    updateRow(e);
    if (e.incoming && !e.error && s?.settings.autoFinish) setTimeout(() => removeRow(e.id), 3000);
  } else if (e.type === "autoAccepted") {
    toast(t("autoAccepted", { from: e.from, count: e.count }));
  } else if (e.type === "history") {
    if (view === "history") loadHistory();
    return;
  }
  refresh();
});

async function server(on) {
  // Durdurulunca yanıt bekleyen gelen istekler de düşer.
  dismiss((p) => p.type === "offer" || (p.type === "pair" && p.incoming));
  await call("server", { on });
}

$("pairingToggle").onclick = () => call("allow_pairing", { on: !s.pairingSeconds });
$("addFiles").onclick = () => call("pick", { folder: false });
$("addFolder").onclick = () => call("pick", { folder: true });
$("clear").onclick = () => call("remove_selected", { index: null });
$("openFolder").onclick = () => call("open_folder");
$("chooseFolder").onclick = () => call("choose_folder");
$("resetFolder").onclick = () => call("reset_folder");
$("serverRestart").onclick = () => server(true);
$("serverStop").onclick = () => server(false);
$("startAgain").onclick = () => server(true);
$("quickOff").onclick = async () => {
  await call("set", { key: "quickSave", value: false });
  await call("set", { key: "quickSaveFavorites", value: false });
};
$("visible").onchange = (ev) => call("set_visible", { visible: ev.target.checked });
$("manual").onsubmit = (ev) => {
  ev.preventDefault();
  call("pair_address", { address: $("address").value });
};

$("advanced").onchange = (ev) => {
  document.body.classList.toggle("show-advanced", ev.target.checked);
  try { localStorage.setItem("advanced", ev.target.checked ? "1" : ""); } catch {}
};
try { $("advanced").checked = !!localStorage.getItem("advanced"); } catch {}
document.body.classList.toggle("show-advanced", $("advanced").checked);

refresh();
setInterval(() => refresh(), 1500);
