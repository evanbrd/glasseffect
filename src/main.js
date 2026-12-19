// Interface du dock : icônes, effet loupe, menus.
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const RADIUS = 24; // doit suivre --radius dans style.css
const GAP = 8; // --gap
const PAD = 9; // --pad
const SEPARATOR_WIDTH = 5; // 1px + 2 × 2px de marge

const $panel = document.getElementById("panel");
const $items = document.getElementById("items");
const $tray = document.getElementById("tray");
const $left = document.getElementById("left");
const $menu = document.getElementById("menu");

let config = null;
let windows = []; // [{ hwnd, title, exe }], de la plus haute à la plus basse
let foreground = 0;
let items = [];
let signature = "";
let hovering = false;

// Les menus se placent d'après la taille « au repos » du dock, jamais d'après sa
// position à l'écran : pendant la loupe ou quand il remonte (masquage auto),
// celle-ci est fausse et les menus le chevauchaient.
const DOCK_BOTTOM = 3; // --bottom
const POPUP_GAP = 20;
// Hauteur du dock au repos (sans effet loupe), calculée sans dépendre de la loupe.
function panelRestHeight() {
  if (!config) return $panel.offsetHeight;
  return Math.max(iconSize(), $tray.offsetHeight, $left.offsetHeight) + PAD * 2;
}
function popupBottom() {
  return DOCK_BOTTOM + panelRestHeight() + POPUP_GAP;
}
let menuOpen = false;
let dragging = null;

const names = new Map(); // exe -> nom lisible (null = en cours)
const icons = new Map(); // chemin -> data URL

const FALLBACK_ICON =
  "data:image/svg+xml," +
  encodeURIComponent(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect x="6" y="6" width="52" height="52" rx="14" fill="#8a8f98"/><rect x="18" y="18" width="28" height="28" rx="6" fill="#d7dbe0"/></svg>'
  );

const norm = (p) => p.toLowerCase();
const baseName = (p) => norm(p || "").split(/[\\/]/).pop();
// Coupe un nom au premier caractère invisible (anciens noms abîmés, ex. « Spotify\u00008… »).
const cleanName = (n) => (n || "").split(/[\u0000-\u001f]/)[0].trim();
const iconSize = () => config.icon_size;

// ---------- Données ----------

// Ordre des apps ouvertes (non épinglées) : celui de leur ouverture. Il ne change
// pas quand on passe une app au premier plan.
let runningOrder = [];

// À quelle icône du dock appartient une fenêtre.
function groupOf(w) {
  const aumid = w.aumid || "";
  const host = w.exe.endsWith("\\applicationframehost.exe");
  // Apps web installées (Chrome, Edge) et apps du Store : une icône chacune.
  if (aumid && (host || /_crx_/i.test(aumid) || !w.exe)) {
    const path = "shell:AppsFolder\\" + aumid;
    return { key: norm(path), path };
  }
  if (!w.exe) return { key: "win:" + w.hwnd, path: "" };
  return { key: w.exe, path: w.exe };
}

function buildItems() {
  const groups = new Map();
  for (const w of windows) {
    const g = groupOf(w);
    if (!groups.has(g.key)) groups.set(g.key, { path: g.path, wins: [] });
    groups.get(g.key).wins.push(w);
  }
  const list = config.pinned.map((p) => ({
    key: norm(p.path),
    name: cleanName(p.name),
    path: p.path,
    args: p.args || "",
    launch: p.launch || "",
    pinned: true,
    wins: [],
  }));
  // Une app épinglée retrouve ses fenêtres même si elle tourne depuis un autre
  // chemin (ex. Claude dans app-1.x\, Spotify du Store) : même chemin, même
  // identifiant d'app Windows, ou à défaut même nom d'exécutable.
  const claimed = new Set();
  const claim = (it, k) => {
    if (!groups.has(k) || claimed.has(k)) return false;
    claimed.add(k);
    it.wins.push(...groups.get(k).wins);
    return true;
  };
  for (const it of list) claim(it, it.key);
  for (const it of list) {
    if (it.wins.length) continue;
    const aumid = [it.launch, it.path]
      .map((x) => norm(x || ""))
      .find((x) => x.startsWith("shell:appsfolder\\"));
    if (aumid) {
      const id = aumid.slice("shell:appsfolder\\".length);
      for (const [k, g] of groups) {
        if (k === aumid || g.wins.some((w) => norm(w.aumid || "") === id)) claim(it, k);
      }
    }
    if (it.wins.length) continue;
    const base = baseName(it.path);
    if (!base.endsWith(".exe")) continue;
    for (const [k, g] of groups) {
      if (g.path && !k.startsWith("shell:") && baseName(g.path) === base) claim(it, k);
    }
  }
  const pinnedKeys = new Set([...list.map((i) => i.key), ...claimed]);
  runningOrder = runningOrder.filter((k) => groups.has(k) && !pinnedKeys.has(k));
  for (const k of groups.keys()) {
    if (!pinnedKeys.has(k) && !runningOrder.includes(k)) runningOrder.push(k);
  }
  for (const key of runningOrder) {
    const g = groups.get(key);
    const name = g.path ? appName(g.path, g.wins[0].title) : g.wins[0].title;
    list.push({ key, name, path: g.path, args: "", pinned: false, wins: g.wins });
  }
  return list;
}

function appName(exe, fallback) {
  if (!names.has(exe)) {
    names.set(exe, null);
    invoke("app_name", { path: exe })
      .then((n) => {
        names.set(exe, cleanName(n) || fallback);
        render();
      })
      .catch(() => names.set(exe, fallback));
  }
  return names.get(exe) || fallback;
}

async function refresh() {
  try {
    [windows, foreground] = await Promise.all([invoke("list_windows"), invoke("get_foreground")]);
  } catch (e) {
    console.error(e);
  }
  render();
}

async function saveConfig() {
  await invoke("save_config", { config });
  signature = "";
  render();
}

const itemByKey = (key) => items.find((i) => i.key === key);

// ---------- Affichage ----------

function render() {
  if (!config) return;
  items = buildItems();
  const sig = items.map((i) => (i.pinned ? "p:" : "r:") + i.key).join("|");
  if (sig !== signature && !dragging) {
    signature = sig;
    rebuild();
  }
  for (const el of $items.querySelectorAll(".item")) {
    const it = itemByKey(el.dataset.key);
    if (!it) continue;
    el.classList.toggle("running", it.wins.length > 0);
    el.classList.toggle("focused", it.wins.some((w) => w.hwnd === foreground));
    el.querySelector(".label").textContent = it.name;
  }
  reportLayout();
}

function loadIcon(path, img, retry = 1) {
  if (!path) {
    img.src = FALLBACK_ICON;
    return;
  }
  if (icons.has(path)) {
    img.src = icons.get(path);
    return;
  }
  if (!img.src) img.src = FALLBACK_ICON;
  invoke("get_icon", { path })
    .then((url) => {
      icons.set(path, url);
      img.src = url;
    })
    .catch(() => {
      // Certaines apps ne donnent leur icône qu'une fois bien lancées : on réessaie.
      if (retry > 0) setTimeout(() => loadIcon(path, img, retry - 1), 3000);
    });
}

function rebuild() {
  $items.replaceChildren();
  let separated = false;
  items.forEach((it, idx) => {
    if (!it.pinned && !separated) {
      separated = true;
      if (idx > 0) {
        const sep = document.createElement("div");
        sep.className = "separator";
        $items.append(sep);
      }
    }
    const el = document.createElement("div");
    el.className = "item";
    el.dataset.key = it.key;
    const img = document.createElement("img");
    img.draggable = false;
    loadIcon(it.path, img);
    const dot = document.createElement("span");
    dot.className = "dot";
    const label = document.createElement("span");
    label.className = "label";
    label.textContent = it.name;
    el.append(img, dot, label);

    el.addEventListener("click", () => onItemClick(el));
    el.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      openItemMenu(el);
    });
    setupDrag(el);
    $items.append(el);
  });
}

// ---------- Actions ----------

async function onItemClick(el) {
  const it = itemByKey(el.dataset.key);
  if (!it) return;
  if (it.wins.length > 1) {
    if (pickerToggled === it.key) pickerToggled = null;
    else openWindowPicker(el, it);
    return;
  }
  if (it.wins.length) {
    await invoke("activate_app", { hwnds: it.wins.map((w) => w.hwnd) });
  } else {
    el.classList.add("launching");
    setTimeout(() => el.classList.remove("launching"), 1800);
    const target = await launchTarget(it);
    try {
      await invoke("launch", target);
    } catch (e) {
      console.error(e);
      // Raccourci retenu cassé : on oublie et on lance le chemin de l'épingle.
      if (target.path !== it.path) {
        forgetLaunch(it);
        await invoke("launch", { path: it.path, args: it.args || null }).catch(console.error);
      }
    }
    bringUpWhenOpen(it.key);
  }
  setTimeout(refresh, 250);
}

// Si l'app lancée (ou déjà ouverte en arrière-plan) montre une fenêtre restée
// derrière les autres, on la passe devant, une seule fois.
function bringUpWhenOpen(key) {
  const t0 = Date.now();
  const check = async () => {
    await refresh();
    const it = itemByKey(key);
    if (it && it.wins.length) {
      if (!it.wins.some((w) => w.hwnd === foreground)) invoke("focus_window", { hwnd: it.wins[0].hwnd });
      return;
    }
    if (Date.now() - t0 < 6000) setTimeout(check, 700);
  };
  setTimeout(check, 700);
}

// Plusieurs fenêtres de la même app : on choisit laquelle passer devant,
// en aperçus des fenêtres (réglable) ou en simple liste.
function openWindowPicker(el, it) {
  const front = it.wins.some((w) => w.hwnd === foreground);
  const pick = (w) => {
    invoke("focus_window", { hwnd: w.hwnd });
    setTimeout(refresh, 250);
  };
  const entries = [{ title: it.name }];
  if (config.window_previews) {
    const row = document.createElement("div");
    row.className = "win-cards";
    for (const w of it.wins) {
      const card = document.createElement("div");
      card.className = "win-card" + (w.hwnd === foreground ? " current" : "");
      card.dataset.hwnd = w.hwnd;
      const head = document.createElement("div");
      head.className = "wc-head";
      const t = document.createElement("span");
      t.textContent = w.title || it.name;
      t.title = w.title || it.name;
      const x = document.createElement("button");
      x.className = "wc-close";
      x.title = "Fermer cette fenêtre";
      x.textContent = "×";
      x.addEventListener("click", (ev) => {
        ev.stopPropagation();
        closeMenu();
        invoke("close_windows", { hwnds: [w.hwnd] });
        setTimeout(refresh, 400);
      });
      head.append(t, x);
      const thumb = document.createElement("div");
      thumb.className = "wc-thumb";
      const img = document.createElement("img");
      img.draggable = false;
      img.src = icons.get(it.path) || FALLBACK_ICON;
      thumb.append(img);
      card.append(head, thumb);
      card.addEventListener("click", () => {
        closeMenu();
        pick(w);
      });
      row.append(card);
    }
    entries.push({ node: row });
  } else {
    for (const w of it.wins) {
      entries.push({ label: w.title || it.name, current: w.hwnd === foreground, action: () => pick(w) });
    }
  }
  entries.push("-");
  if (front) {
    entries.push({
      label: "Tout réduire",
      action: () => {
        invoke("activate_app", { hwnds: it.wins.map((w) => w.hwnd) });
        setTimeout(refresh, 250);
      },
    });
  }
  entries.push({
    label: "Nouvelle fenêtre",
    action: () => invoke("launch", { path: it.launch || it.path, args: it.args || null }).catch(console.error),
  });
  const r = el.getBoundingClientRect();
  openMenu(entries, r.left + r.width / 2);
  $menu.classList.add("picker");
  pickerKey = it.key;
  if (config.window_previews) setTimeout(placeThumbs, 200); // après l'animation d'ouverture
}

// Les aperçus sont dessinés par Windows par-dessus le dock, dans chaque cadre.
function placeThumbs() {
  if (!menuOpen || !$menu.classList.contains("picker")) return;
  const slots = [...$menu.querySelectorAll(".win-card")].map((c) => {
    const r = c.querySelector(".wc-thumb").getBoundingClientRect();
    return { hwnd: Number(c.dataset.hwnd), rect: { x: r.left + 4, y: r.top + 4, width: r.width - 8, height: r.height - 8 } };
  });
  if (slots.length) invoke("show_thumbs", { slots }).catch(console.error);
}

function forgetLaunch(it) {
  it.launch = "";
  const p = config.pinned.find((x) => norm(x.path) === it.key);
  if (p && p.launch) {
    p.launch = "";
    invoke("save_config", { config }).catch(console.error);
  }
}

// Comment lancer une app épinglée : de préférence comme le menu Démarrer
// (raccourci ou shell:AppsFolder), retrouvé une fois puis gardé dans les réglages.
async function launchTarget(it) {
  if (it.launch) return { path: it.launch, args: null };
  if (!it.pinned || it.args || it.path.startsWith("shell:") || it.path.toLowerCase().endsWith(".lnk"))
    return { path: it.path, args: it.args };
  const apps = await invoke("list_apps").catch(() => []);
  const match = apps.find((a) => a.exe && norm(a.exe) === it.key);
  if (!match) return { path: it.path, args: it.args };
  const p = config.pinned.find((x) => norm(x.path) === it.key);
  if (p) {
    p.launch = match.id;
    invoke("save_config", { config }).catch(console.error);
  }
  it.launch = match.id;
  return { path: match.id, args: null };
}

function pin(it) {
  config.pinned.push({ name: it.name, path: it.path, args: it.args, launch: it.launch || "" });
  saveConfig();
}

function unpin(it) {
  config.pinned = config.pinned.filter((p) => norm(p.path) !== it.key);
  saveConfig();
}

// ---------- Glisser pour placer les icônes où on veut ----------
// Toute icône du dock se déplace à la souris. Une app ouverte qu'on déplace
// est gardée dans le dock à l'endroit choisi. On peut aussi glisser une app
// depuis le menu des apps directement sur le dock.

function setupDrag(el) {
  el.draggable = true;
  el.addEventListener("dragstart", (e) => {
    dragging = el;
    unmagnify();
    e.dataTransfer.effectAllowed = "move";
    e.dataTransfer.setData("text/ge-dock", el.dataset.key);
    setTimeout(() => el.classList.add("dragging"), 0);
  });
  el.addEventListener("dragover", (e) => {
    if (!dragging || dragging === el) return;
    e.preventDefault();
    const r = el.getBoundingClientRect();
    const before = e.clientX < r.left + r.width / 2;
    $items.insertBefore(dragging, before ? el : el.nextSibling);
  });
  el.addEventListener("dragend", () => {
    el.classList.remove("dragging");
    const key = el.dataset.key;
    dragging = null;
    const order = [...$items.querySelectorAll(".item")].map((n) => n.dataset.key);
    const it = itemByKey(key);
    if (it && !it.pinned && it.path) {
      config.pinned.push({ name: it.name, path: it.path, args: it.args || "" });
    }
    const pos = (p) => {
      const i = order.indexOf(norm(p.path));
      return i < 0 ? 1e9 : i;
    };
    config.pinned.sort((a, b) => pos(a) - pos(b));
    signature = "";
    saveConfig();
  });
}

// Une app glissée depuis le menu des apps : on la garde à l'endroit du dépôt.
function dropIndex(clientX) {
  const pinnedEls = [...$items.querySelectorAll(".item")].filter((n) => itemByKey(n.dataset.key)?.pinned);
  let i = 0;
  for (const n of pinnedEls) {
    const r = n.getBoundingClientRect();
    if (clientX > r.left + r.width / 2) i++;
  }
  return i;
}

$panel.addEventListener("dragover", (e) => {
  if (dragging || !e.dataTransfer.types.includes("text/ge-app")) return;
  e.preventDefault();
  e.dataTransfer.dropEffect = "copy";
  $panel.classList.add("drop-target");
});
$panel.addEventListener("dragleave", () => $panel.classList.remove("drop-target"));
$panel.addEventListener("drop", (e) => {
  $panel.classList.remove("drop-target");
  const raw = e.dataTransfer.getData("text/ge-app");
  if (!raw) return;
  e.preventDefault();
  const app = JSON.parse(raw);
  config.pinned = config.pinned.filter((p) => norm(p.path) !== norm(app.path));
  config.pinned.splice(dropIndex(e.clientX), 0, { name: app.name, path: app.path, args: "", launch: app.launch || "" });
  if (typeof closeLauncher === "function") closeLauncher(true);
  signature = "";
  saveConfig();
});

// ---------- Effet loupe ----------

let magX = 0; // position de la souris pendant l'effet loupe
let magItem = null; // icône grossie

function magnify(clientX) {
  magX = clientX;
  const s = iconSize();
  const children = [...$items.children];
  let x = 0;
  const centers = children.map((c) => {
    const w = c.classList.contains("separator") ? SEPARATOR_WIDTH : s;
    const center = x + w / 2;
    x += w + GAP;
    return center;
  });
  const trayWidth = $tray.offsetWidth + SEPARATOR_WIDTH + GAP * 2;
  const leftWidth = $left.offsetWidth + GAP;
  const baseWidth = x - GAP + PAD * 2 + trayWidth + leftWidth;
  const rel = clientX - (window.innerWidth / 2 - baseWidth / 2 + PAD + leftWidth);
  // Seule l'icône sous la souris grossit ; les voisines gardent leur taille.
  const max = config.magnification;
  let hit = null;
  children.forEach((c, i) => {
    if (c.classList.contains("separator")) return;
    if (Math.abs(rel - centers[i]) <= (s + GAP) / 2) hit = c;
  });
  if (hit === magItem) return;
  magItem = hit;
  $panel.classList.add("settle");
  for (const c of children) {
    if (c.classList.contains("separator")) continue;
    c.style.width = c.style.height = c === hit ? s * max + "px" : "";
  }
  followLayout(220);
}

function unmagnify() {
  hovering = false;
  magItem = null;
  $panel.classList.add("settle");
  for (const c of $items.querySelectorAll(".item")) c.style.width = c.style.height = "";
  // Le panneau rétrécit en douceur : le verre le suit pendant l'animation.
  const end = performance.now() + 260;
  const follow = () => {
    reportLayout();
    if (performance.now() < end) requestAnimationFrame(follow);
  };
  requestAnimationFrame(follow);
}

// ---------- Animations : les menus sortent du dock et y rentrent ----------

const POP_IN_MS = 280;
const POP_OUT_MS = 170;

// Le verre (fenêtre native) suit le menu pendant toute l'animation.
function followLayout(ms) {
  const end = performance.now() + ms;
  const step = () => {
    reportLayout();
    if (performance.now() < end) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

// Fait sortir `el` du dock, depuis le bouton `from` (ou le centre du dock).
function popIn(el, from) {
  el.classList.remove("pop-out");
  const r = el.getBoundingClientRect();
  const src = (from || $panel).getBoundingClientRect();
  const ox = src.left + src.width / 2 - r.left;
  el.style.transformOrigin = `${Math.round(ox)}px calc(100% + ${POPUP_GAP + 10}px)`;
  el.classList.remove("pop-in");
  void el.offsetWidth; // relance l'animation
  el.classList.add("pop-in");
  followLayout(POP_IN_MS + 40);
  if (typeof liquidPopupNow === "function") liquidPopupNow(el);
}

// Fait rentrer `el` dans le dock, puis le cache.
function popOut(el) {
  if (el.hidden) return;
  el.classList.remove("pop-in");
  el.classList.add("pop-out");
  followLayout(POP_OUT_MS + 40);
  clearTimeout(el._popTimer);
  el._popTimer = setTimeout(() => {
    if (!el.classList.contains("pop-out")) return;
    el.classList.remove("pop-out");
    el.hidden = true;
    reportLayout();
  }, POP_OUT_MS);
}

// Menu en train de se refermer : son verre le suit tant qu'aucun autre n'est ouvert.
function closingPopupRect() {
  const el = document.querySelector(".popup.pop-out:not([hidden])");
  if (!el) return null;
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

function hoverZone() {
  const r = $panel.getBoundingClientRect();
  const extra = iconSize() * (config.magnification - 1) + 6;
  // Jusqu'au bord de l'écran : la souris tout en bas reste « sur » le dock.
  return { left: r.left, right: r.right, top: r.top - extra, bottom: window.innerHeight };
}

document.addEventListener("mousemove", (e) => {
  if (!config || menuOpen || dragging) return;
  const z = hoverZone();
  const inside = e.clientX >= z.left && e.clientX <= z.right && e.clientY >= z.top && e.clientY <= z.bottom;
  if (inside) {
    if (!hovering) {
      hovering = true;
      if (memLow) {
        memLow = false;
        invoke("set_memory_low", { low: false }).catch(() => {});
      }
      $panel.classList.remove("settle");
    }
    magnify(e.clientX);
  } else if (hovering) {
    unmagnify();
  }
});

// ---------- Masquage automatique (option) ----------

let tucked = false;
let pointerInside = false;
let tuckTimer = null;

function anyPopupOpen() {
  return (
    menuOpen ||
    (typeof ccOpen !== "undefined" && ccOpen) ||
    (typeof launcherOpen !== "undefined" && launcherOpen) ||
    (typeof calendarOpen !== "undefined" && calendarOpen) ||
    (typeof settingsOpen !== "undefined" && settingsOpen) ||
    (typeof playerOpen !== "undefined" && playerOpen) ||
    (typeof bgOpen !== "undefined" && bgOpen)
  );
}

function scheduleTuck() {
  clearTimeout(tuckTimer);
  if (!config || !config.auto_hide || tucked) return;
  tuckTimer = setTimeout(() => {
    if (config.auto_hide && !pointerInside && !anyPopupOpen() && !dragging) setTucked(true);
  }, 200);
}

function setTucked(on) {
  if (tucked === on) return;
  tucked = on;
  clearTimeout(tuckTimer);
  if (on) unmagnify();
  document.body.classList.toggle("tucked", on);
  // Le verre réapparaît une fois le dock remonté.
  setTimeout(reportLayout, on ? 0 : 160);
}

listen("pointer-entered", () => {
  pointerInside = true;
  clearTimeout(tuckTimer);
  if (tucked) setTucked(false);
});

// Retour après un plein écran : on replace tout le verre.
listen("dock-shown", () => {
  lastPanel = lastHit = lastPopup = lastLive = "";
  reportLayout();
});

listen("pointer-left", () => {
  pointerInside = false;
  if (hovering) unmagnify();
  scheduleTuck();
});

// Clic ailleurs sur l'écran : on ferme ce qui est ouvert.
listen("outside-click", (e) => {
  // Clic dans le menu d'une app ouvert depuis la flèche : la flèche reste ouverte.
  const inAppMenu = e && e.payload === true;
  if (menuOpen) closeMenu();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeLauncher === "function") closeLauncher();
  if (typeof closeCalendar === "function") closeCalendar();
  if (typeof closePlayer === "function") closePlayer();
  if (typeof closeBgApps === "function" && !inAppMenu) closeBgApps();
  if (typeof closeSettings === "function" && settingsCanAutoClose()) closeSettings();
});

// ---------- Position du verre et zone cliquable ----------

let layoutQueued = false;
let lastPanel = "";
let lastHit = "";
let lastPopup = "";
let lastLive = "";

// ---------- Forme du verre pendant l'effet loupe ----------
// Le haut du verre suit les icônes grossies, toujours à la même distance au-dessus
// d'elles ; ailleurs il reste à sa hauteur normale. Renvoie les points du contour
// (en px, relatifs au coin haut-gauche du dock), ou null quand le dock est au repos.

const SHAPE_STEP = 3;
let $outline = null;
let $dockBg = null;

function dockShape() {
  if (!hovering) return null;
  const pr = $panel.getBoundingClientRect();
  const W = Math.round(pr.width);
  const H = Math.round(pr.height);
  const rest = Math.min(H, panelRestHeight());
  if (!W || H <= rest + 0.5) return null;
  const n = W + 1;
  const step = new Float32Array(n).fill(rest);
  // Chaque icône grossie pousse le verre : son contour arrondi, décalé de PAD vers l'extérieur.
  for (const c of $items.children) {
    if (c.classList.contains("separator")) continue;
    const r = c.getBoundingClientRect();
    const need = pr.bottom - r.top + PAD;
    if (need <= rest + 0.5) continue;
    const size = r.width;
    const Rr = size * 0.42 + PAD; // haut bien arrondi, comme une bulle
    const l = r.left - pr.left - PAD;
    const rr = r.right - pr.left + PAD;
    const a = Math.max(0, Math.floor(l));
    const b = Math.min(W, Math.ceil(rr));
    for (let x = a; x <= b; x++) {
      const dx = x < l + Rr ? l + Rr - x : x > rr - Rr ? x - (rr - Rr) : 0;
      const v = need - (dx ? Rr - Math.sqrt(Math.max(0, Rr * Rr - dx * dx)) : 0);
      if (step[x] < v) step[x] = v;
    }
  }
  // Bulle serrée : le verre épouse l'icône survolée puis redescend en pente douce
  // (jupe en cosinus) sur une courte distance, sans toucher les autres icônes.
  const w = Math.max(8, Math.round(iconSize() * 0.55));
  const skirt = Array.from({ length: 2 * w + 1 }, (_, i) => (Math.cos(((i - w) / w) * Math.PI) + 1) / 2);
  const h = new Float32Array(n);
  for (let x = 0; x < n; x++) {
    let v = step[x];
    for (let d = -w; d <= w; d++) {
      const y = x + d;
      if (y < 0 || y >= n) continue;
      const t = rest + (step[y] - rest) * skirt[d + w];
      if (t > v) v = t;
    }
    h[x] = Math.min(H, v);
  }

  // Contour : haut (avec les coins arrondis du dock), puis le bas arrondi.
  const R = RADIUS;
  const pts = [];
  const corner = (x) => {
    const dx = x < R ? R - x : x > W - R ? x - (W - R) : 0;
    return dx ? R - Math.sqrt(Math.max(0, R * R - dx * dx)) : 0;
  };
  for (let x = 0; x <= W; x += x < R || x > W - R - SHAPE_STEP ? 1 : SHAPE_STEP) {
    pts.push([x, H - h[x] + corner(x)]);
  }
  if (pts[pts.length - 1][0] !== W) pts.push([W, H - h[W] + corner(W)]);
  for (let i = 0; i <= 8; i++) {
    const t = (i / 8) * (Math.PI / 2);
    pts.push([W - R + R * Math.cos(t), H - R + R * Math.sin(t)]);
  }
  for (let i = 0; i <= 8; i++) {
    const t = Math.PI / 2 + (i / 8) * (Math.PI / 2);
    pts.push([R + R * Math.cos(t), H - R + R * Math.sin(t)]);
  }
  return pts.map(([x, y]) => [Math.round(x * 10) / 10, Math.round(y * 10) / 10]);
}

function applyShape(pts) {
  if (!pts) {
    if ($panel.classList.contains("shaped")) {
      $panel.classList.remove("shaped");
      const lq = $panel.querySelector(":scope > .lq");
      if (lq) lq.style.clipPath = "";
    }
    return;
  }
  // Seuls le fond, le verre liquide et le liseré prennent la forme : les infobulles restent visibles.
  if (!$dockBg) {
    $dockBg = document.createElement("div");
    $dockBg.className = "dock-bg";
    $panel.prepend($dockBg);
  }
  $panel.classList.add("shaped");
  const clip = "polygon(" + pts.map(([x, y]) => `${x}px ${y}px`).join(",") + ")";
  $dockBg.style.clipPath = clip;
  const lq = $panel.querySelector(":scope > .lq");
  if (lq) lq.style.clipPath = clip;
  if (!$outline) {
    $outline = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    $outline.classList.add("dock-outline");
    $outline.innerHTML =
      '<defs><linearGradient id="dock-outline-g" x1="0" y1="0" x2="0" y2="1">' +
      '<stop offset="0" stop-color="#fff" stop-opacity=".62"/><stop offset=".5" stop-color="#fff" stop-opacity=".16"/>' +
      '<stop offset="1" stop-color="#fff" stop-opacity=".5"/></linearGradient></defs><path/>';
    $panel.append($outline);
  }
  $outline.querySelector("path").setAttribute("d", "M" + pts.map(([x, y]) => `${x} ${y}`).join("L") + "Z");
}

function reportLayout() {
  if (layoutQueued || !config) return;
  layoutQueued = true;
  requestAnimationFrame(() => {
    layoutQueued = false;
    if (tucked) {
      // Dock caché : plus de verre, seule une fine bande en bas de l'écran le fait revenir.
      const prev = { "glass-dock": lastPanel, "glass-live": lastLive, "glass-popup": lastPopup };
      for (const label in prev) {
        if (prev[label] !== "null") invoke("set_glass", { label, rect: null, radius: 0 }).catch(console.error);
      }
      lastPanel = lastLive = lastPopup = "null";
      // Zone qui fait revenir le dock : le bas de l'écran, un peu plus haute sous le dock.
      const pr = $panel.getBoundingClientRect();
      const strip = pr.width
        ? { x: Math.max(0, pr.left - 60), y: window.innerHeight - 8, width: pr.width + 120, height: 8 }
        : { x: 0, y: window.innerHeight - 3, width: window.innerWidth, height: 3 };
      const sk = JSON.stringify(strip);
      if (sk !== lastHit) {
        lastHit = sk;
        invoke("set_hit_rect", { rect: strip, popup: false }).catch(console.error);
      }
      return;
    }
    if (!anyPopupOpen() && !pointerInside) scheduleTuck();
    const r = $panel.getBoundingClientRect();
    const panel = { x: r.left, y: r.top, width: r.width, height: r.height };
    const shape = dockShape();
    applyShape(shape);
    const pk = JSON.stringify(panel) + JSON.stringify(shape);
    if (pk !== lastPanel) {
      lastPanel = pk;
      const liquid = typeof lqActive !== "undefined" && lqActive;
      invoke("set_glass", { label: "glass-dock", rect: liquid ? null : panel, radius: RADIUS, shape }).catch(console.error);
    }

    const popup =
      (typeof controlRect === "function" && controlRect()) ||
      (typeof launcherRect === "function" && launcherRect()) ||
      (typeof calendarRect === "function" && calendarRect()) ||
      (typeof settingsRect === "function" && settingsRect()) ||
      (typeof playerRect === "function" && playerRect()) ||
      (typeof bgappsRect === "function" && bgappsRect()) ||
      closingPopupRect() ||
      null;
    const ck = JSON.stringify(popup);
    if (ck !== lastPopup) {
      lastPopup = ck;
      const liquidPop = typeof lqActive !== "undefined" && lqActive;
      invoke("set_glass", { label: "glass-popup", rect: liquidPop ? null : popup, radius: 20 }).catch(console.error);
    }

    const live = typeof liveRect === "function" ? liveRect() : null;
    const lk = JSON.stringify(live);
    if (lk !== lastLive) {
      lastLive = lk;
      const liquid = typeof lqActive !== "undefined" && lqActive;
      invoke("set_glass", { label: "glass-live", rect: liquid ? null : live, radius: live ? live.height / 2 : 0 }).catch(console.error);
    }

    const z = hoverZone();
    let left = z.left;
    let top = hovering ? z.top : r.top;
    let right = z.right;
    const bottom = z.bottom;
    const extra = [];
    if (menuOpen) extra.push($menu.getBoundingClientRect());
    if (popup) extra.push({ left: popup.x, right: popup.x + popup.width, top: popup.y });
    if (live) extra.push({ left: live.x, right: live.x + live.width, top: live.y });
    for (const m of extra) {
      left = Math.min(left, m.left);
      right = Math.max(right, m.right);
      top = Math.min(top, m.top);
    }
    const hit = { x: left, y: top, width: right - left, height: bottom - top };
    const hk = JSON.stringify(hit) + (!!popup || menuOpen);
    if (hk !== lastHit) {
      lastHit = hk;
      invoke("set_hit_rect", { rect: hit, popup: !!popup || menuOpen }).catch(console.error);
    }
  });
}

// ---------- Menus ----------

function openMenu(entries, anchorX, anchorY) {
  $menu.replaceChildren();
  $menu.classList.remove("picker");
  for (const e of entries) {
    if (e === "-") {
      $menu.append(document.createElement("hr"));
    } else if (e.node) {
      $menu.append(e.node);
    } else if (e.title) {
      const t = document.createElement("div");
      t.className = "title";
      t.textContent = e.title;
      $menu.append(t);
    } else {
      const b = document.createElement("button");
      b.textContent = e.label;
      if (e.danger) b.className = "danger";
      if (e.current) b.className = "current";
      b.title = e.label;
      b.addEventListener("click", () => {
        closeMenu();
        e.action();
      });
      $menu.append(b);
    }
  }
  unmagnify();
  if (anchorY == null && typeof closeControl === "function") closeControl();
  menuOpen = true;
  document.body.classList.add("menu-open");
  $menu.hidden = false;
  // Taille réelle du menu (getBoundingClientRect donnerait la taille réduite du
  // début de l'animation, et le menu s'ouvrait trop bas, coupé par le bas de l'écran).
  const m = { width: $menu.offsetWidth, height: $menu.offsetHeight };
  const p = $panel.getBoundingClientRect();
  const left = Math.max(8, Math.min(anchorX - m.width / 2, window.innerWidth - m.width - 8));
  $menu.style.left = left + "px";
  const top = anchorY != null ? Math.min(anchorY, window.innerHeight - m.height - 8) : p.top - m.height - 12;
  $menu.style.top = Math.max(8, top) + "px";
  reportLayout();
}

function closeMenu() {
  if ($menu.querySelector(".win-card")) invoke("show_thumbs", { slots: [] }).catch(() => {});
  menuOpen = false;
  document.body.classList.remove("menu-open");
  $menu.hidden = true;
  reportLayout();
}

let pickerKey = null; // icône dont le choix de fenêtre est ouvert
let pickerToggled = null; // re-clic sur cette icône : on ferme sans rouvrir

document.addEventListener("mousedown", (e) => {
  if (menuOpen && !$menu.contains(e.target)) {
    const item = e.target.closest && e.target.closest(".item");
    pickerToggled = $menu.classList.contains("picker") && item && item.dataset.key === pickerKey ? pickerKey : null;
    closeMenu();
  }
});

function openItemMenu(el) {
  const it = itemByKey(el.dataset.key);
  if (!it) return;
  const entries = [{ title: it.name }];
  if (it.wins.length > 1 || (it.wins.length === 1 && it.wins[0].title !== it.name)) {
    for (const w of it.wins) {
      entries.push({ label: w.title, action: () => invoke("focus_window", { hwnd: w.hwnd }) });
    }
    entries.push("-");
  }
  if (it.path) {
    entries.push({
      label: it.wins.length ? "Nouvelle fenêtre" : "Ouvrir",
      action: () => invoke("launch", { path: it.path, args: it.args }).catch(console.error),
    });
  }
  if (it.pinned) entries.push({ label: "Retirer du dock", action: () => unpin(it) });
  else if (it.path) entries.push({ label: "Garder dans le dock", action: () => pin(it) });
  if (it.wins.length) {
    entries.push("-");
    entries.push({
      label: it.wins.length > 1 ? `Fermer les ${it.wins.length} fenêtres` : "Fermer la fenêtre",
      danger: true,
      action: () => {
        invoke("close_windows", { hwnds: it.wins.map((w) => w.hwnd) });
        setTimeout(refresh, 400);
      },
    });
  }
  const r = el.getBoundingClientRect();
  openMenu(entries, r.left + r.width / 2);
}

$panel.addEventListener("contextmenu", (e) => {
  e.preventDefault();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeLauncher === "function") closeLauncher();
  openMenu(
    [
      { title: "GlassEffect" },
      { label: "Réglages…", action: () => openSettings() },
      { label: "Ajouter une app au dock…", action: () => openLauncher(false, true) },
      "-",
      {
        label: config.hide_taskbar ? "Afficher la barre des tâches Windows" : "Cacher la barre des tâches Windows",
        action: () => {
          config.hide_taskbar = !config.hide_taskbar;
          saveConfig();
        },
      },
      {
        label: config.win_key_launcher
          ? "Touche Windows : revenir au menu Démarrer de Windows"
          : "Touche Windows : ouvrir le menu des apps du dock",
        action: () => {
          config.win_key_launcher = !config.win_key_launcher;
          saveConfig();
        },
      },
      ...(typeof updateVersion !== "undefined" && updateVersion
        ? ["-", { label: "Installer la mise à jour " + updateVersion, action: () => installUpdateFromMenu() }]
        : []),
      "-",
      { label: "Quitter GlassEffect", danger: true, action: () => invoke("quit") },
    ],
    e.clientX
  );
});

// Pas de menu du navigateur ailleurs.
document.addEventListener("contextmenu", (e) => e.preventDefault());

// ---------- Démarrage ----------

const $clock = document.getElementById("clock");
function tickClock() {
  const now = new Date();
  $clock.querySelector(".time").textContent = now.toLocaleTimeString("fr-FR", { hour: "2-digit", minute: "2-digit" });
  $clock.querySelector(".date").textContent = now.toLocaleDateString("fr-FR", { weekday: "short", day: "numeric", month: "short" });
}

// Opacité du fond des panneaux (0 = flou seul, 100 = fond sombre d'origine).
function applyBgOpacity() {
  const v = config.bg_opacity ?? 50;
  document.documentElement.style.setProperty("--bg-a", String(v / 100));
}

async function init() {
  tickClock();
  setInterval(tickClock, 5000);
  config = await invoke("get_config");
  document.documentElement.style.setProperty("--icon", config.icon_size + "px");
  document.body.classList.toggle("light", config.theme === "light");
  applyBgOpacity();
  await refresh();
  // Windows prévient le dock quand une fenêtre s'ouvre, se ferme ou passe devant :
  // pas besoin de vérifier sans arrêt. Un contrôle lent reste là par sécurité.
  listen("windows-changed", refresh);
  setInterval(refresh, 10000);
}

init();

// ---------- Mémoire ----------
// Au repos (souris loin, aucun menu), le moteur web libère ses caches.
let memLow = false;
let lastBusy = Date.now();
setInterval(() => {
  const busy = hovering || pointerInside || anyPopupOpen();
  if (busy) lastBusy = Date.now();
  const low = !busy && Date.now() - lastBusy > 8000;
  if (low !== memLow) {
    memLow = low;
    invoke("set_memory_low", { low }).catch(() => {});
  }
}, 1000);
