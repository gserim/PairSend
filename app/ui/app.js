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
  refresh();
}

// Liste yalnızca değişince yeniden çizilir; yoksa tıklamalar kaybolur.
let last = "";
async function refresh() {
  const s = await invoke("state");
  const snapshot = JSON.stringify(s);
  if (snapshot === last) return;
  last = snapshot;

  $("name").textContent = s.name;
  // Phones have no folder picker, drag and drop, or "open folder".
  $("addFolder").hidden = $("openFolder").hidden = s.mobile;
  $("savedTo").hidden = !s.mobile;
  $("drop").textContent = t(s.mobile ? "dropPhone" : "drop");
  $("fp").textContent = s.fingerprint.slice(0, 16);
  $("visible").checked = s.visible;
  $("myaddr").textContent = s.ips.map((ip) => (s.port === 53530 ? ip : `${ip}:${s.port}`)).join(", ") || t("noNetwork");

  $("selected").replaceChildren(...s.selected.map((f, index) =>
    el("li", { className: "item" },
      el("span", { className: "grow", textContent: f.dir ? `📁 ${f.name}` : f.name }),
      el("span", { className: "muted", textContent: f.dir ? t("folder") : size(f.size) }),
      el("button", { className: "link", textContent: t("remove"), onclick: () => call("remove_selected", { index }) }))));
  $("clear").hidden = $("selected").children.length === 0;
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
      row.append(
        el("button", { className: "link", textContent: t("unpair"), onclick: () => call("unpair", args) }),
        el("button", { className: "primary", textContent: t("send"), disabled: !reachable || !s.selected.length, onclick: () => call("send", args) }));
    } else {
      row.append(el("button", { textContent: t("pair"), onclick: () => call("pair", args) }));
    }
    return row;
  }));
}

// ── Onay pencereleri (sırayla gösterilir) ──
const queue = [];
let current = null;

function showNext() {
  if (current || !queue.length) return;
  current = queue.shift();
  const e = current;
  const pairing = e.type === "pair";
  $("pTitle").textContent = t(pairing ? "pairTitle" : "offerTitle");
  $("pText").textContent = pairing
    ? t("pairText", { name: e.name })
    : t("offerText", { from: e.from, count: e.count, total: size(e.total) });
  $("pCode").textContent = pairing ? e.code : "";
  $("pFiles").replaceChildren(...(pairing ? [] : e.files.map((f) => el("li", { textContent: `${f.path} — ${size(f.size)}` }))));
  if (!pairing && e.count > e.files.length) $("pFiles").append(el("li", { textContent: t("more", { n: e.count - e.files.length }) }));
  $("pYes").textContent = t(pairing ? "codesMatch" : "accept");
  $("pNo").disabled = $("pYes").disabled = false;
  $("prompt").showModal();
  // Yanlışlıkla Enter'a basmak onaylamasın.
  $("pNo").focus();
}

function closeCurrent() {
  $("prompt").close();
  current = null;
  showNext();
}

function respond(ok) {
  invoke("answer", { prompt: current.prompt, ok });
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
    $("transfers").prepend(el("li", { className: "item" }, el("span", { className: "grow" }, row.title, row.info), row.stop, row.bar));
    $("transfersBox").hidden = false;
    rows.set(e.id, row);
  }
  row.event = e;
  paintRow(row);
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
  }
  refresh();
});

$("addFiles").onclick = () => call("pick", { folder: false });
$("addFolder").onclick = () => call("pick", { folder: true });
$("clear").onclick = () => call("remove_selected", { index: null });
$("openFolder").onclick = () => call("open_folder");
$("visible").onchange = (ev) => call("set_visible", { visible: ev.target.checked });
$("manual").onsubmit = (ev) => {
  ev.preventDefault();
  call("pair_address", { address: $("address").value });
};

$("lang").onchange = (ev) => {
  setLanguage(ev.target.value);
  rows.forEach(paintRow);
  last = "";
  refresh();
};

setLanguage(lang);
refresh();
setInterval(refresh, 1500);
