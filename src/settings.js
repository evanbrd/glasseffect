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
  <div class="set-title">Réglages</div>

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
    <div class="set-row">
      <span>Verre</span>
      <div class="segmented" id="set-theme">
        <button data-v="dark">Sombre</button>
        <button data-v="light">Clair</button>
      </div>
    </div>
  </div>

  <div class="set-group">
    <label class="set-row toggle"><span>Verre liquide <small class="set-note">(un peu plus gourmand)</small></span><input type="checkbox" id="set-liquid" /></label>
    <label class="set-row toggle"><span>Masquer le dock automatiquement</span><input type="checkbox" id="set-autohide" /></label>
    <label class="set-row toggle"><span>Cacher la barre des tâches Windows</span><input type="checkbox" id="set-taskbar" /></label>
    <label class="set-row toggle" id="row-tbglass"><span>Barre des tâches Windows en verre</span><input type="checkbox" id="set-tbglass" /></label>
    <label class="set-row toggle"><span>La touche Windows ouvre le menu des apps</span><input type="checkbox" id="set-winkey" /></label>
    <label class="set-row toggle"><span>Afficher la musique à côté du dock</span><input type="checkbox" id="set-live" /></label>
    <label class="set-row toggle"><span>Lancer GlassEffect au démarrage de Windows</span><input type="checkbox" id="set-autostart" /></label>
  </div>

  <div class="set-footer">
    <button class="set-quit">Quitter GlassEffect</button>
    <span class="spacer"></span>
    <button class="set-done">Terminé</button>
  </div>
`;

const s$ = (sel) => $settings.querySelector(sel);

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
  const p = $panel.getBoundingClientRect();
  const w = $settings.offsetWidth;
  $settings.style.left = Math.max(8, window.innerWidth / 2 - w / 2) + "px";
  $settings.style.bottom = window.innerHeight - p.top + 12 + "px";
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
  for (const b of s$("#set-theme").children) b.classList.toggle("on", b.dataset.v === config.theme);
  s$("#set-taskbar").checked = config.hide_taskbar;
  s$("#set-autohide").checked = config.auto_hide;
  s$("#set-liquid").checked = config.liquid_glass;
  s$("#set-tbglass").checked = config.taskbar_glass;
  s$("#row-tbglass").hidden = config.hide_taskbar;
  s$("#set-winkey").checked = config.win_key_launcher;
  s$("#set-live").checked = config.show_live;
  invoke("get_autostart").then((on) => (s$("#set-autostart").checked = on));
  s$(".welcome").hidden = config.welcomed;
  s$(".set-title").hidden = !config.welcomed;
  s$(".set-done").textContent = config.welcomed ? "Terminé" : "C'est parti";
}

function openSettings() {
  if (menuOpen) closeMenu();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeLauncher === "function") closeLauncher();
  if (typeof closeCalendar === "function") closeCalendar();
  if (typeof closePlayer === "function") closePlayer();
  unmagnify();
  settingsOpen = true;
  settingsOpenedAt = Date.now();
  fillSettings();
  $settings.hidden = false;
  placeSettings();
}

function closeSettings() {
  if (!settingsOpen) return;
  settingsOpen = false;
  $settings.hidden = true;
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
bindToggle("#set-live", "show_live", () => typeof refreshLive === "function" && refreshLive());

s$("#set-autostart").addEventListener("change", (e) => {
  invoke("set_autostart", { on: e.target.checked }).catch(() => (e.target.checked = !e.target.checked));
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
