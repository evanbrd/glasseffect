// Réglages du dock, et accueil au premier lancement.

const $settings = document.getElementById("settings");
let settingsOpen = false;
let settingsOpenedAt = 0;

$settings.innerHTML = `
  <div class="welcome" hidden>
    <div class="welcome-logo">${ICONS.grid}</div>
    <h1>Bienvenue dans GlassEffect</h1>
    <p>Ton dock remplace la barre des tâches. Règle-le ici : tout change en direct.
       Tu retrouveras ces réglages au clic droit sur le dock.</p>
  </div>

  <div class="set-main">
    <nav class="set-nav">
      <div class="set-title">Réglages</div>
      <button data-tab="look" class="on">Apparence</button>
      <button data-tab="dock">Dock</button>
      <button data-tab="winkey">Touche Windows</button>
      <button data-tab="system">Système</button>
    </nav>

    <div class="set-body">
      <section data-tab="look">
        <h2>Apparence</h2>
        <div class="set-group">
          <div class="set-row">
            <span>Verre</span>
            <div class="segmented" id="set-theme">
              <button data-v="dark">Sombre</button>
              <button data-v="light">Clair</button>
            </div>
          </div>
          <label class="set-row">
            <span>Opacité du fond</span>
            <input type="range" id="set-bg" min="0" max="100" step="5" />
            <span class="set-value" id="set-bg-v"></span>
          </label>
          <label class="set-row toggle"><span>Verre liquide <small class="set-note">(un peu plus gourmand)</small></span><input type="checkbox" id="set-liquid" /></label>
        </div>
        <p class="set-help">L'opacité règle le fond du dock, du menu des apps, du lecteur et de tous les menus : à 0 % on ne garde que le flou, à 100 % le fond est sombre.</p>
      </section>

      <section data-tab="dock" hidden>
        <h2>Dock</h2>
        <div class="set-group">
          <label class="set-row">
            <span>Taille des icônes</span>
            <input type="range" id="set-size" min="32" max="72" step="2" />
            <span class="set-value" id="set-size-v"></span>
          </label>
          <label class="set-row">
            <span>Effet loupe</span>
            <input type="range" id="set-mag" min="1" max="2" step="0.1" />
            <span class="set-value" id="set-mag-v"></span>
          </label>
        </div>
        <div class="set-group">
          <div class="set-row">
            <span>Écran du dock</span>
            <select id="set-monitor" class="set-select"></select>
          </div>
        </div>
        <div class="set-group">
          <label class="set-row toggle"><span>Masquer le dock automatiquement</span><input type="checkbox" id="set-autohide" /></label>
          <label class="set-row toggle"><span>Afficher la musique à côté du dock</span><input type="checkbox" id="set-live" /></label>
          <label class="set-row toggle"><span>Aperçu des fenêtres (app avec plusieurs fenêtres)</span><input type="checkbox" id="set-previews" /></label>
          <label class="set-row toggle"><span>Cacher la barre des tâches Windows</span><input type="checkbox" id="set-taskbar" /></label>
          <label class="set-row toggle" id="row-tbglass"><span>Barre des tâches Windows en verre</span><input type="checkbox" id="set-tbglass" /></label>
        </div>
        <p class="set-help">Glisse une icône pour la déplacer, ou glisse une app depuis le menu des apps pour l'ajouter.</p>
      </section>

      <section data-tab="winkey" hidden>
        <h2>Touche Windows</h2>
        <div class="set-group">
          <label class="set-row toggle"><span>La touche Windows ouvre le menu des apps</span><input type="checkbox" id="set-winkey" /></label>
        </div>
        <div class="set-group">
          <div class="set-row tall">
            <span>Bloquer la touche Windows à 100 %<br /><small class="set-note">Administrateur + redémarrage du PC.</small><br /><small class="set-note" id="set-remap-msg"></small></span>
            <button class="set-btn" id="set-remap">Activer</button>
          </div>
        </div>
      </section>

      <section data-tab="system" hidden>
        <h2>Système</h2>
        <div class="set-group">
          <label class="set-row toggle"><span>Lancer GlassEffect au démarrage de Windows</span><input type="checkbox" id="set-autostart" /></label>
        </div>
        <div class="set-group">
          <div class="set-row tall">
            <span>Mises à jour <small class="set-note" id="set-ver"></small><br /><small class="set-note" id="set-upd-msg"></small></span>
            <button class="set-btn" id="set-update">Rechercher</button>
          </div>
        </div>
      </section>
    </div>
  </div>

  <div class="set-footer">
    <button class="set-quit">Quitter GlassEffect</button>
    <span class="spacer"></span>
    <button class="set-done">Terminé</button>
  </div>
`;

const s$ = (sel) => $settings.querySelector(sel);
const s$All = (sel) => $settings.querySelectorAll(sel);

function settingsRect() {
  if (!settingsOpen) return null;
  const r = $settings.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

// Pendant l'accueil, un clic ailleurs ne ferme pas la fenêtre.
function settingsCanAutoClose() {
  return config.welcomed && Date.now() - settingsOpenedAt > 300;
}

function placeSettings() {
  // Jamais plus haut que la place au-dessus du dock : le milieu défile, le bas reste visible.
  $settings.style.maxHeight = Math.max(240, window.innerHeight - popupBottom() - 10) + "px";
  const w = $settings.offsetWidth;
  $settings.style.left = Math.max(8, window.innerWidth / 2 - w / 2) + "px";
  $settings.style.bottom = popupBottom() + "px";
  reportLayout();
}

const saveSettings = (() => {
  let t = null;
  return () => {
    clearTimeout(t);
    t = setTimeout(() => invoke("save_config", { config }).catch(console.error), 300);
  };
})();

function fillSettings() {
  s$("#set-size").value = config.icon_size;
  s$("#set-size-v").textContent = config.icon_size + " px";
  s$("#set-mag").value = config.magnification;
  s$("#set-mag-v").textContent = config.magnification <= 1.001 ? "Non" : "×" + config.magnification.toFixed(1);
  s$("#set-bg").value = config.bg_opacity ?? 50;
  s$("#set-bg-v").textContent = (config.bg_opacity ?? 50) + " %";
  for (const b of s$("#set-theme").children) b.classList.toggle("on", b.dataset.v === config.theme);
  s$("#set-taskbar").checked = config.hide_taskbar;
  s$("#set-autohide").checked = config.auto_hide;
  s$("#set-liquid").checked = config.liquid_glass;
  s$("#set-tbglass").checked = config.taskbar_glass;
  s$("#row-tbglass").hidden = config.hide_taskbar;
  s$("#set-winkey").checked = config.win_key_launcher;
  s$("#set-live").checked = config.show_live;
  s$("#set-previews").checked = config.window_previews !== false;
  invoke("get_autostart").then((on) => (s$("#set-autostart").checked = on));
  fillUpdate();
  fillRemap();
  fillMonitors();
  s$(".welcome").hidden = config.welcomed;
  $settings.classList.toggle("welcoming", !config.welcomed);
  s$(".set-done").textContent = config.welcomed ? "Terminé" : "C'est parti";
}

function openSettings() {
  if (menuOpen) closeMenu();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeLauncher === "function") closeLauncher();
  if (typeof closeCalendar === "function") closeCalendar();
  if (typeof closeBgApps === "function") closeBgApps();
  if (typeof closePlayer === "function") closePlayer();
  unmagnify();
  settingsOpen = true;
  settingsOpenedAt = Date.now();
  fillSettings();
  $settings.hidden = false;
  placeSettings();
  popIn($settings);
}

function closeSettings() {
  if (!settingsOpen) return;
  settingsOpen = false;
  popOut($settings);
  if (!config.welcomed) {
    config.welcomed = true;
    saveSettings();
  }
  reportLayout();
}

document.addEventListener("mousedown", (e) => {
  if (settingsOpen && !$settings.contains(e.target) && !$menu.contains(e.target) && settingsCanAutoClose())
    closeSettings();
});

s$("#set-size").addEventListener("input", (e) => {
  config.icon_size = Number(e.target.value);
  document.documentElement.style.setProperty("--icon", config.icon_size + "px");
  s$("#set-size-v").textContent = config.icon_size + " px";
  saveSettings();
  requestAnimationFrame(placeSettings);
});

s$("#set-mag").addEventListener("input", (e) => {
  config.magnification = Number(e.target.value);
  s$("#set-mag-v").textContent = config.magnification <= 1.001 ? "Non" : "×" + config.magnification.toFixed(1);
  saveSettings();
});

s$("#set-bg").addEventListener("input", (e) => {
  config.bg_opacity = Number(e.target.value);
  applyBgOpacity();
  s$("#set-bg-v").textContent = config.bg_opacity + " %";
  saveSettings();
});

for (const b of s$("#set-theme").children) {
  b.addEventListener("click", () => {
    config.theme = b.dataset.v;
    document.body.classList.toggle("light", config.theme === "light");
    fillSettings();
    saveSettings();
  });
}

const bindToggle = (id, key, after) =>
  s$(id).addEventListener("change", (e) => {
    config[key] = e.target.checked;
    saveSettings();
    if (after) after();
  });
bindToggle("#set-taskbar", "hide_taskbar", fillSettings);
bindToggle("#set-tbglass", "taskbar_glass");
bindToggle("#set-liquid", "liquid_glass", () => typeof liquidLoop === "function" && liquidLoop());
bindToggle("#set-autohide", "auto_hide", () => {
  if (!config.auto_hide) setTucked(false);
});
bindToggle("#set-winkey", "win_key_launcher");
bindToggle("#set-previews", "window_previews");
bindToggle("#set-live", "show_live", () => typeof refreshLive === "function" && refreshLive());

s$("#set-autostart").addEventListener("change", (e) => {
  invoke("set_autostart", { on: e.target.checked }).catch(() => (e.target.checked = !e.target.checked));
});

// ---------- Onglets ----------

function showTab(tab) {
  for (const b of s$All(".set-nav button")) b.classList.toggle("on", b.dataset.tab === tab);
  for (const sec of s$All(".set-body section")) sec.hidden = sec.dataset.tab !== tab;
  s$(".set-body").scrollTop = 0;
}
for (const b of s$All(".set-nav button")) b.addEventListener("click", () => showTab(b.dataset.tab));

// ---------- Écran du dock ----------

async function fillMonitors() {
  const list = await invoke("list_monitors").catch(() => []);
  const sel = s$("#set-monitor");
  sel.replaceChildren();
  const def = document.createElement("option");
  def.value = "";
  def.textContent = "Écran principal";
  sel.append(def);
  for (const m of list) {
    const o = document.createElement("option");
    o.value = m.name;
    o.textContent = m.label;
    sel.append(o);
  }
  sel.value = list.some((m) => m.name === config.monitor) ? config.monitor : "";
  s$("#set-monitor").closest(".set-group").hidden = list.length < 2;
}

s$("#set-monitor").addEventListener("change", (e) => {
  config.monitor = e.target.value;
  invoke("save_config", { config }).catch(console.error);
});

s$(".set-done").addEventListener("click", closeSettings);
s$(".set-quit").addEventListener("click", () => invoke("quit"));

// Premier lancement : on accueille avec les réglages.
(function waitConfig() {
  if (!config) return setTimeout(waitConfig, 100);
  if (!config.welcomed) {
    openSettings();
    // Lancer au démarrage est activé par défaut, comme pour une barre des tâches.
    invoke("set_autostart", { on: true })
      .then(() => (s$("#set-autostart").checked = true))
      .catch(() => {});
  }
})();

// ---------- Mises à jour ----------

let updateVersion = null; // version plus récente trouvée, s'il y en a une
let updateBusy = false;

function fillUpdate() {
  invoke("app_version").then((v) => (s$("#set-ver").textContent = "version " + v)).catch(() => {});
  const btn = s$("#set-update");
  const msg = s$("#set-upd-msg");
  if (updateBusy) return;
  if (updateVersion) {
    btn.textContent = "Mettre à jour";
    btn.classList.add("primary");
    msg.textContent = "La version " + updateVersion + " est disponible.";
  } else {
    btn.textContent = "Rechercher";
    btn.classList.remove("primary");
  }
}

async function checkUpdate(quiet) {
  try {
    updateVersion = await invoke("check_update");
    if (!quiet) s$("#set-upd-msg").textContent = updateVersion ? "" : "GlassEffect est à jour.";
  } catch (e) {
    if (!quiet) s$("#set-upd-msg").textContent = "Impossible de vérifier (" + e + ").";
  }
  fillUpdate();
}

s$("#set-update").addEventListener("click", async () => {
  if (updateBusy) return;
  const btn = s$("#set-update");
  const msg = s$("#set-upd-msg");
  if (!updateVersion) {
    btn.textContent = "Recherche…";
    await checkUpdate(false);
    return;
  }
  updateBusy = true;
  btn.textContent = "Téléchargement…";
  msg.textContent = "GlassEffect va se fermer, s'installer puis se relancer tout seul.";
  try {
    await invoke("install_update");
  } catch (e) {
    updateBusy = false;
    msg.textContent = "La mise à jour a échoué (" + e + ").";
    fillUpdate();
  }
});

function installUpdateFromMenu() {
  openSettings();
  showTab("system");
  s$("#set-update").click();
}

// Vérifie sans bruit au démarrage, puis toutes les 6 heures.
setTimeout(() => checkUpdate(true), 20000);
setInterval(() => checkUpdate(true), 6 * 3600 * 1000);

// ---------- Touche Windows redirigée au niveau du clavier ----------

let remapOn = false;
let remapChanged = false; // modifié pendant cette session : il faut redémarrer

async function fillRemap() {
  try {
    remapOn = await invoke("winkey_remap_status");
  } catch {}
  const btn = s$("#set-remap");
  btn.textContent = remapOn ? "Retirer" : "Activer";
  btn.classList.toggle("primary", !remapOn);
  s$("#set-remap-msg").textContent = remapChanged
    ? "Redémarre ton PC pour que ce soit pris en compte."
    : remapOn
      ? "Actif : Windows ne voit plus la touche, elle ouvre notre menu. Si GlassEffect est fermé, elle ne fait rien."
      : "Windows ne verra plus du tout la touche Windows : plus aucun menu Démarrer ni recherche.";
}

s$("#set-remap").addEventListener("click", async () => {
  const msg = s$("#set-remap-msg");
  msg.textContent = "Accepte la demande d'autorisation de Windows…";
  try {
    await invoke("winkey_remap_set", { on: !remapOn });
    remapChanged = true;
  } catch (e) {
    msg.textContent = "Pas fait : " + e + ".";
    return;
  }
  fillRemap();
});
