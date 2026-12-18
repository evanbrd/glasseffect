// Centre de contrôle : Wi-Fi, Bluetooth, musique, luminosité, son, sortie audio,
// volume par app (menu déroulant) et alimentation.

const $cc = document.getElementById("cc");
const $ccBtn = document.getElementById("cc-btn");
$ccBtn.innerHTML = ICONS.wifi + ICONS.speaker + '<span class="batt" hidden></span>';

// Batterie à côté du wifi et du son (cachée sur un PC sans batterie).
const $batt = $ccBtn.querySelector(".batt");
function batteryIcon(pct, charging) {
  const w = Math.max(1.5, (15 * pct) / 100);
  const low = pct <= 20 && !charging;
  return `<svg viewBox="0 0 26 24" class="batt-svg${low ? " low" : ""}"><rect x="1.5" y="6.5" width="20" height="11" rx="3" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="23" y="10" width="2" height="4" rx="1" fill="currentColor"/><rect x="4" y="9" width="${w.toFixed(1)}" height="6" rx="1.4" fill="currentColor" class="batt-fill"/>${
    charging ? '<path d="M12.6 7.2 9 12.6h3l-1 4.2 3.8-5.6h-3z" fill="#ffd54a" stroke="rgba(0,0,0,.45)" stroke-width=".6"/>' : ""
  }</svg>`;
}
async function refreshBattery() {
  const b = await invoke("battery").catch(() => null);
  if (!b) {
    $batt.hidden = true;
    return;
  }
  $batt.hidden = false;
  $batt.innerHTML = batteryIcon(b.percent, b.charging) + `<small>${b.percent}%</small>`;
  $batt.title = `Batterie : ${b.percent} %${b.charging ? " (en charge)" : ""}`;
}
refreshBattery();
setInterval(refreshBattery, 30000);

let ccOpen = false;
let ccTimer = null;
let ccState = null;
let appsOpen = false;
let devicesOpen = false;
const busy = new Set(); // curseurs que l'utilisateur est en train de bouger

$cc.innerHTML = `
  <div class="cc-row two">
    <button class="tile" id="cc-wifi">
      <span class="tile-icon">${ICONS.wifi}</span>
      <span class="tile-text"><b>Wi-Fi</b><small></small></span>
    </button>
    <button class="tile" id="cc-bt">
      <span class="tile-icon">${ICONS.bluetooth}</span>
      <span class="tile-text"><b>Bluetooth</b><small></small></span>
    </button>
  </div>

  <div class="tile media" id="cc-media" hidden>
    <div class="cover"></div>
    <div class="media-text"><b></b><small></small></div>
    <div class="media-btns">
      <button data-act="previous" title="Précédent">${ICONS.prev}</button>
      <button data-act="toggle" class="toggle" title="Lecture / pause">${ICONS.play}</button>
      <button data-act="next" title="Suivant">${ICONS.next}</button>
    </div>
  </div>

  <div class="slider-row" id="cc-bright" hidden>
    <span class="row-icon">${ICONS.sun}</span>
    <input type="range" min="0" max="100" step="1" />
    <span class="value"></span>
  </div>

  <div class="slider-row" id="cc-vol">
    <button class="row-icon" id="cc-mute" title="Couper le son">${ICONS.speaker}</button>
    <input type="range" min="0" max="100" step="1" />
    <span class="value"></span>
    <button class="row-icon small" id="cc-dev-btn" title="Choisir la sortie audio">${ICONS.headphones}</button>
  </div>
  <div class="list" id="cc-devices" hidden></div>

  <button class="dropdown" id="cc-apps-btn">
    <span class="row-icon">${ICONS.mixer}</span><span>Volume des apps</span><span class="chev">${ICONS.chevronDown}</span>
  </button>
  <div class="list" id="cc-apps" hidden></div>

  <div class="cc-bottom">
    <button data-uri="ms-screenclip:" title="Capture d'écran">${ICONS.capture}</button>
    <button data-uri="ms-settings:" title="Paramètres Windows">${ICONS.settings}</button>
    <span class="spacer"></span>
    <button data-power="lock" title="Verrouiller">${ICONS.lock}</button>
    <button data-power="sleep" title="Veille">${ICONS.moon}</button>
    <button data-power="restart" data-confirm="1" title="Redémarrer">${ICONS.restart}</button>
    <button data-power="shutdown" data-confirm="1" title="Éteindre">${ICONS.power}</button>
  </div>
  <div class="cc-hint" hidden></div>
`;

const q = (sel) => $cc.querySelector(sel);
const throttle = (fn, ms) => {
  let last = 0;
  let timer = null;
  return (...args) => {
    const now = Date.now();
    clearTimeout(timer);
    if (now - last >= ms) {
      last = now;
      fn(...args);
    } else {
      timer = setTimeout(() => {
        last = Date.now();
        fn(...args);
      }, ms - (now - last));
    }
  };
};

function setRange(input, percent) {
  input.value = percent;
  input.style.setProperty("--fill", percent + "%");
}

function bindSlider(input, key, onChange) {
  input.addEventListener("pointerdown", () => busy.add(key));
  input.addEventListener("pointerup", () => setTimeout(() => busy.delete(key), 600));
  input.addEventListener("input", () => {
    input.style.setProperty("--fill", input.value + "%");
    onChange(Number(input.value));
  });
}

// ---------- Ouverture / fermeture ----------

function controlRect() {
  if (!ccOpen) return null;
  const r = $cc.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

function placeControl() {
  const p = $panel.getBoundingClientRect();
  const w = $cc.offsetWidth;
  $cc.style.left = Math.max(8, Math.min(p.right - w, window.innerWidth - w - 8)) + "px";
  $cc.style.bottom = popupBottom() + "px";
  reportLayout();
}

async function openControl() {
  if (menuOpen) closeMenu();
  if (typeof closeLauncher === "function") closeLauncher();
  if (typeof closeCalendar === "function") closeCalendar();
  if (typeof closeBgApps === "function") closeBgApps();
  if (typeof closeSettings === "function") closeSettings();
  if (typeof closePlayer === "function") closePlayer();
  unmagnify();
  ccOpen = true;
  $cc.hidden = false;
  $ccBtn.classList.add("active");
  placeControl();
  popIn($cc, $ccBtn);
  refreshControl();
  invoke("get_brightness")
    .then((b) => {
      q("#cc-bright").hidden = b == null;
      if (b != null && !busy.has("bright")) {
        setRange(q("#cc-bright input"), b);
        q("#cc-bright .value").textContent = b + " %";
      }
      placeControl();
    })
    .catch(() => {});
  clearInterval(ccTimer);
  ccTimer = setInterval(refreshControl, 1500);
}

function closeControl() {
  if (!ccOpen) return;
  ccOpen = false;
  popOut($cc);
  $ccBtn.classList.remove("active");
  clearInterval(ccTimer);
  resetConfirm();
  reportLayout();
}

$ccBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  ccOpen ? closeControl() : openControl();
});

document.addEventListener("mousedown", (e) => {
  if (ccOpen && !$cc.contains(e.target) && !$ccBtn.contains(e.target)) closeControl();
});

// ---------- État ----------

async function refreshControl() {
  try {
    ccState = await invoke("control_state");
  } catch (e) {
    console.error(e);
    return;
  }
  const s = ccState;

  const wifi = q("#cc-wifi");
  wifi.classList.toggle("on", !!s.wifi);
  wifi.querySelector(".tile-icon").innerHTML = s.wifi ? ICONS.wifi : ICONS.wifiOff;
  wifi.querySelector("small").textContent = s.wifi ? s.wifi.ssid : "Non connecté";
  wifi.title = s.wifi ? `${s.wifi.ssid} · signal ${s.wifi.signal} %` : "";

  const bt = q("#cc-bt");
  bt.classList.toggle("on", s.bluetooth === true);
  bt.disabled = s.bluetooth == null;
  bt.querySelector("small").textContent =
    s.bluetooth == null ? "Indisponible" : s.bluetooth ? "Activé" : "Désactivé";

  const media = q("#cc-media");
  media.hidden = !s.media;
  if (s.media) {
    media.querySelector("b").textContent = s.media.title;
    media.querySelector("small").textContent = s.media.artist;
    const cover = media.querySelector(".cover");
    if (s.media.cover) {
      if (cover.dataset.src !== s.media.cover) {
        cover.dataset.src = s.media.cover;
        cover.style.backgroundImage = `url("${s.media.cover}")`;
        cover.innerHTML = "";
      }
    } else {
      cover.dataset.src = "";
      cover.style.backgroundImage = "";
      cover.innerHTML = ICONS.note;
    }
    media.querySelector(".toggle").innerHTML = s.media.playing ? ICONS.pause : ICONS.play;
  }

  if (s.audio) {
    const pct = Math.round(s.audio.volume * 100);
    if (!busy.has("vol")) {
      setRange(q("#cc-vol input"), pct);
      q("#cc-vol .value").textContent = pct + " %";
    }
    q("#cc-mute").innerHTML = s.audio.muted ? ICONS.speakerMute : ICONS.speaker;
    q("#cc-vol").classList.toggle("muted", s.audio.muted);
    const current = s.audio.devices.find((d) => d.default);
    q("#cc-dev-btn").title = "Sortie audio : " + (current ? current.name : "aucune");
    renderDevices();
  }
  if (appsOpen) refreshApps();
  placeControl();
}

// ---------- Actions ----------

q("#cc-wifi").addEventListener("click", () => invoke("open_uri", { uri: "ms-availablenetworks:" }));
q("#cc-wifi").addEventListener("contextmenu", (e) => {
  e.preventDefault();
  invoke("open_uri", { uri: "ms-settings:network-wifi" });
});

q("#cc-bt").addEventListener("click", async () => {
  if (!ccState || ccState.bluetooth == null) return;
  try {
    await invoke("set_bluetooth", { on: !ccState.bluetooth });
  } catch {
    invoke("open_uri", { uri: "ms-settings:bluetooth" });
  }
  refreshControl();
});
q("#cc-bt").addEventListener("contextmenu", (e) => {
  e.preventDefault();
  invoke("open_uri", { uri: "ms-settings:bluetooth" });
});

for (const b of $cc.querySelectorAll(".media-btns button")) {
  b.addEventListener("click", async () => {
    await invoke("media_control", { action: b.dataset.act }).catch(console.error);
    setTimeout(refreshControl, 250);
  });
}

const sendBrightness = throttle((v) => invoke("set_brightness", { value: v }), 250);
bindSlider(q("#cc-bright input"), "bright", (v) => {
  q("#cc-bright .value").textContent = v + " %";
  sendBrightness(v);
});

const sendVolume = throttle((v) => invoke("set_volume", { value: v / 100 }), 60);
bindSlider(q("#cc-vol input"), "vol", (v) => {
  q("#cc-vol .value").textContent = v + " %";
  if (ccState?.audio?.muted) {
    ccState.audio.muted = false;
    invoke("set_muted", { muted: false });
  }
  sendVolume(v);
});

q("#cc-mute").addEventListener("click", async () => {
  if (!ccState?.audio) return;
  await invoke("set_muted", { muted: !ccState.audio.muted });
  refreshControl();
});

// Sortie audio : le raccourci ouvre la liste des périphériques.
q("#cc-dev-btn").addEventListener("click", () => {
  devicesOpen = !devicesOpen;
  q("#cc-devices").hidden = !devicesOpen;
  q("#cc-dev-btn").classList.toggle("active", devicesOpen);
  renderDevices();
  placeControl();
});

function renderDevices() {
  const list = q("#cc-devices");
  if (!devicesOpen || !ccState?.audio) return;
  const sig = JSON.stringify(ccState.audio.devices);
  if (list.dataset.sig === sig) return;
  list.dataset.sig = sig;
  list.replaceChildren();
  const title = document.createElement("div");
  title.className = "list-title";
  title.textContent = "Sortie audio";
  list.append(title);
  for (const d of ccState.audio.devices) {
    const b = document.createElement("button");
    b.className = "list-item" + (d.default ? " selected" : "");
    b.innerHTML = `<span class="check">${d.default ? ICONS.check : ""}</span><span class="name"></span>`;
    b.querySelector(".name").textContent = d.name;
    b.addEventListener("click", async () => {
      await invoke("set_output_device", { id: d.id }).catch(console.error);
      list.dataset.sig = "";
      refreshControl();
    });
    list.append(b);
  }
  const more = document.createElement("button");
  more.className = "list-item more";
  more.textContent = "Plus de réglages du son";
  more.addEventListener("click", () => invoke("open_uri", { uri: "ms-settings:sound" }));
  list.append(more);
}

// Volume des apps : menu déroulant, fermé par défaut.
q("#cc-apps-btn").addEventListener("click", () => {
  appsOpen = !appsOpen;
  q("#cc-apps").hidden = !appsOpen;
  q("#cc-apps-btn").classList.toggle("open", appsOpen);
  if (appsOpen) refreshApps();
  placeControl();
});

async function refreshApps() {
  let apps;
  try {
    apps = await invoke("app_volumes");
  } catch (e) {
    console.error(e);
    return;
  }
  const list = q("#cc-apps");
  const keys = apps.map((a) => a.path).join("|");
  if (list.dataset.keys !== keys) {
    list.dataset.keys = keys;
    list.replaceChildren();
    if (!apps.length) {
      const empty = document.createElement("div");
      empty.className = "list-title";
      empty.textContent = "Aucune app ne joue de son";
      list.append(empty);
    }
    for (const a of apps) {
      const row = document.createElement("div");
      row.className = "app-row";
      row.dataset.path = a.path;
      row.innerHTML = `<img alt="" /><span class="name"></span><input type="range" min="0" max="100" step="1" /><button class="mute"></button>`;
      row.querySelector(".name").textContent = a.name;
      const img = row.querySelector("img");
      if (a.path) loadIcon(a.path, img);
      else img.replaceWith(Object.assign(document.createElement("span"), { className: "sys", innerHTML: ICONS.speaker }));
      const key = "app:" + a.path;
      const send = throttle((v) => invoke("set_app_volume", { path: a.path, volume: v / 100 }), 60);
      bindSlider(row.querySelector("input"), key, send);
      row.querySelector(".mute").addEventListener("click", async () => {
        const muted = row.classList.contains("muted");
        await invoke("set_app_volume", { path: a.path, muted: !muted });
        refreshApps();
      });
      list.append(row);
    }
    placeControl();
  }
  for (const a of apps) {
    const row = [...list.querySelectorAll(".app-row")].find((r) => r.dataset.path === a.path);
    if (!row) continue;
    if (!busy.has("app:" + a.path)) setRange(row.querySelector("input"), Math.round(a.volume * 100));
    row.classList.toggle("muted", a.muted);
    row.querySelector(".mute").innerHTML = a.muted ? ICONS.speakerMute : ICONS.speaker;
  }
}

// Raccourcis du bas. Redémarrer et Éteindre demandent un second clic.
let confirmTimer = null;
function resetConfirm() {
  clearTimeout(confirmTimer);
  for (const b of $cc.querySelectorAll(".confirming")) b.classList.remove("confirming");
  q(".cc-hint").hidden = true;
}

for (const b of $cc.querySelectorAll(".cc-bottom button")) {
  b.addEventListener("click", () => {
    if (b.dataset.uri) {
      closeControl();
      invoke("open_uri", { uri: b.dataset.uri });
      return;
    }
    if (b.dataset.confirm && !b.classList.contains("confirming")) {
      resetConfirm();
      b.classList.add("confirming");
      const hint = q(".cc-hint");
      hint.textContent = `Clique encore pour ${b.title.toLowerCase()} le PC`;
      hint.hidden = false;
      placeControl();
      confirmTimer = setTimeout(() => {
        resetConfirm();
        placeControl();
      }, 3000);
      return;
    }
    resetConfirm();
    closeControl();
    invoke("power", { action: b.dataset.power });
  });
}
