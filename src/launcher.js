// Menu des apps : toutes les apps du PC, avec recherche et navigation au clavier.

const $launcher = document.getElementById("launcher");
const $launcherBtn = document.getElementById("launcher-btn");
const $search = document.getElementById("search");
const $grid = document.getElementById("grid");
const $empty = document.getElementById("launcher-empty");
$launcherBtn.innerHTML = ICONS.grid;
$launcher.querySelector(".search-icon").innerHTML = ICONS.search;

const COLUMNS = 6;
let launcherOpen = false;
let openedAt = 0;
let allApps = [];
let shown = [];
let selected = 0;
let category = "all";

// ---------- Favoris et catégories ----------

const CATEGORIES = [
  ["all", "Toutes"],
  ["fav", "★ Favoris"],
  ["games", "Jeux"],
  ["web", "Internet"],
  ["chat", "Communication"],
  ["media", "Musique et vidéo"],
  ["create", "Création"],
  ["office", "Bureautique"],
  ["dev", "Développement"],
  ["other", "Autres"],
];
// Mots-clés cherchés dans le nom et le chemin de l'app (dans cet ordre).
const CATEGORY_WORDS = {
  games: ["steam", "epic games", "riot", "valorant", "league of legends", "minecraft", "roblox", "battle.net",
    "ubisoft", "ea app", "origin", "gog", "xbox", "fortnite", "rockstar", "overwatch", "rocket league",
    "playnite", "steamapps", "jeu", "jeux", "game", "games", "launcher", "curseforge", "lunar client", "faceit"],
  web: ["chrome", "edge", "firefox", "opera", "brave", "vivaldi", "tor browser", "navigateur", "internet"],
  chat: ["discord", "teams", "zoom", "whatsapp", "telegram", "skype", "signal", "slack", "outlook", "mail",
    "courrier", "thunderbird", "messenger", "teamspeak"],
  create: ["photoshop", "illustrator", "premiere", "after effects", "lightroom", "blender", "gimp", "krita",
    "paint", "figma", "canva", "davinci", "capcut", "clipchamp", "adobe", "inkscape", "affinity", "photos",
    "fl studio", "ableton", "audacity", "obs"],
  media: ["spotify", "vlc", "musique", "music", "deezer", "itunes", "lecteur multimédia", "media player",
    "netflix", "prime video", "disney", "plex", "foobar", "films", "video", "vidéo", "twitch", "youtube"],
  office: ["word", "excel", "powerpoint", "onenote", "access", "publisher", "libreoffice", "bloc-notes",
    "notepad", "wordpad", "acrobat", "pdf", "office", "calendrier", "calendar", "notion", "obsidian",
    "calculatrice", "onedrive", "dropbox", "google drive"],
  dev: ["visual studio", "code", "intellij", "pycharm", "android studio", "git", "docker", "terminal",
    "powershell", "invite de commandes", "node", "python", "postman", "wsl", "unity", "unreal", "cursor",
    "claude", "github"],
};
const catCache = new Map();

function categoryOf(app) {
  if (catCache.has(app.id)) return catCache.get(app.id);
  const n = fold(app.name + " " + (app.exe || ""));
  const words = n.split(/[^a-z0-9.+]+/).filter(Boolean);
  let cat = "other";
  for (const [c, keys] of Object.entries(CATEGORY_WORDS)) {
    const hit = keys.some((k) => {
      const f = fold(k);
      return f.includes(" ") || f.includes("-") || f.includes("\\") ? n.includes(f) : words.some((w) => w === f || w.startsWith(f));
    });
    if (hit) {
      cat = c;
      break;
    }
  }
  catCache.set(app.id, cat);
  return cat;
}

const isFavorite = (app) => (config.favorites || []).includes(app.id);

function toggleFavorite(app) {
  const favs = new Set(config.favorites || []);
  favs.has(app.id) ? favs.delete(app.id) : favs.add(app.id);
  config.favorites = [...favs];
  invoke("save_config", { config }).catch(console.error);
  filter(false);
}

const $cats = document.getElementById("cats");
function renderCats() {
  $cats.replaceChildren();
  for (const [id, label] of CATEGORIES) {
    if (id === "fav" && !(config.favorites || []).length) continue;
    if (id !== "all" && id !== "fav" && !allApps.some((a) => categoryOf(a) === id)) continue;
    const b = document.createElement("button");
    b.className = "cat" + (category === id ? " on" : "");
    b.textContent = label;
    b.addEventListener("click", () => {
      category = id;
      renderCats();
      filter();
    });
    $cats.append(b);
  }
}

const fold = (s) =>
  s
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .toLowerCase();

function launcherRect() {
  if (!launcherOpen) return null;
  const r = $launcher.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

function placeLauncher() {
  const w = $launcher.offsetWidth;
  $launcher.style.left = Math.max(8, window.innerWidth / 2 - w / 2) + "px";
  $launcher.style.bottom = popupBottom() + "px";
  reportLayout();
}

// viaKey : ouvert par la touche Windows. Le dock ne passe alors PAS au premier plan
// (ça réveillait le menu Démarrer) : les frappes arrivent par notre crochet clavier.
let typingByHook = false;

async function openLauncher(viaKey = false, addHint = false) {
  if (tucked) setTucked(false);
  if (menuOpen) closeMenu();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeCalendar === "function") closeCalendar();
  if (typeof closeBgApps === "function") closeBgApps();
  if (typeof closeSettings === "function") closeSettings();
  if (typeof closePlayer === "function") closePlayer();
  unmagnify();
  launcherOpen = true;
  openedAt = Date.now();
  $launcher.hidden = false;
  $launcherBtn.classList.add("active");
  $search.value = "";
  category = "all";
  placeLauncher();
  popIn($launcher, $launcherBtn);
  $launcher.classList.toggle("add-hint", addHint === true);
  typingByHook = viaKey === true;
  if (typingByHook) invoke("launcher_keys", { on: true }).catch(() => {});
  else $search.focus();
  try {
    allApps = await invoke("list_apps");
  } catch (e) {
    console.error(e);
  }
  renderCats();
  filter();
}

function closeLauncher(keepFocus = false) {
  if (!launcherOpen) return;
  launcherOpen = false;
  if (typingByHook) invoke("launcher_keys", { on: false }).catch(() => {});
  typingByHook = false;
  popOut($launcher);
  $launcherBtn.classList.remove("active");
  reportLayout();
  // Une app vient d'être lancée : c'est elle qui prendra le premier plan.
  if (!keepFocus) invoke("restore_focus").catch(() => {});
}

function toggleLauncher(viaKey = false) {
  launcherOpen ? closeLauncher() : openLauncher(viaKey);
}

$launcherBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  toggleLauncher();
});
listen("toggle-launcher", () => toggleLauncher(true));

// Frappes envoyées par le crochet clavier (« =x » pour un caractère, sinon le nom de la touche).
listen("launcher-key", (e) => {
  if (!launcherOpen) return;
  const k = e.payload;
  if (k.startsWith("=")) {
    $search.value += k.slice(1);
    filter();
  } else if (k === "Backspace") {
    $search.value = $search.value.slice(0, -1);
    filter();
  } else {
    handleSearchKey(k.replace(/^\+/, ""), false);
  }
});

document.addEventListener("mousedown", (e) => {
  if (!launcherOpen) return;
  if ($launcher.contains(e.target) || $launcherBtn.contains(e.target) || $menu.contains(e.target)) return;
  closeLauncher();
});

// Le dock perd le clavier (Alt+Tab, clic ailleurs) : on ferme.
window.addEventListener("blur", () => {
  if (launcherOpen && Date.now() - openedAt > 400) closeLauncher();
});

// ---------- Recherche ----------

function filter(resetScroll = true) {
  const q = fold($search.value.trim());
  let base = allApps;
  if (category === "fav") base = allApps.filter(isFavorite);
  else if (category !== "all") base = allApps.filter((a) => categoryOf(a) === category);
  if (!q) {
    // Les favoris d'abord.
    shown = [...base.filter(isFavorite), ...base.filter((a) => !isFavorite(a))];
  } else {
    shown = base
      .map((a) => {
        const n = fold(a.name);
        let score = -1;
        if (n.startsWith(q)) score = 0;
        else if (n.split(/[\s\-_.]+/).some((w) => w.startsWith(q))) score = 1;
        else if (n.includes(q)) score = 2;
        return { a, score };
      })
      .filter((x) => x.score >= 0)
      .sort((x, y) => x.score - y.score || isFavorite(y.a) - isFavorite(x.a) || x.a.name.localeCompare(y.a.name, "fr"))
      .map((x) => x.a);
  }
  selected = 0;
  renderGrid(resetScroll);
}

$search.addEventListener("input", filter);

const iconObserver = new IntersectionObserver(
  (entries) => {
    for (const e of entries) {
      if (!e.isIntersecting) continue;
      const img = e.target;
      iconObserver.unobserve(img);
      loadIcon(img.dataset.path, img);
    }
  },
  { root: $grid, rootMargin: "120px" }
);

function renderGrid(resetScroll = true) {
  const keep = $grid.scrollTop;
  iconObserver.disconnect();
  $grid.replaceChildren();
  $empty.hidden = shown.length > 0 || allApps.length === 0;
  shown.forEach((app, i) => {
    const b = document.createElement("button");
    b.className = "app" + (i === selected ? " selected" : "") + (isFavorite(app) ? " fav" : "");
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.dataset.path = app.id;
    const name = document.createElement("span");
    name.textContent = app.name;
    const star = document.createElement("i");
    star.className = "fav-star";
    star.textContent = "★";
    star.title = isFavorite(app) ? "Retirer des favoris" : "Ajouter aux favoris";
    star.addEventListener("click", (e) => {
      e.stopPropagation();
      toggleFavorite(app);
    });
    b.append(img, name, star);
    b.title = app.name;
    b.addEventListener("click", () => launchApp(app));
    // Glisser une app sur le dock pour l'y garder.
    b.draggable = true;
    b.addEventListener("dragstart", (e) => {
      e.dataTransfer.effectAllowed = "copy";
      e.dataTransfer.setData("text/ge-app", JSON.stringify({ name: app.name, path: app.exe || app.id, launch: app.id }));
    });
    b.addEventListener("mousemove", () => select(i, false));
    b.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      e.stopPropagation();
      appMenu(app, e.clientX, e.clientY);
    });
    $grid.append(b);
    iconObserver.observe(img);
  });
  $grid.scrollTop = resetScroll ? 0 : keep;
}

function select(i, scroll = true) {
  if (!shown.length) return;
  selected = Math.max(0, Math.min(shown.length - 1, i));
  $grid.querySelectorAll(".app").forEach((el, j) => el.classList.toggle("selected", j === selected));
  if (scroll) $grid.children[selected]?.scrollIntoView({ block: "nearest" });
}

function handleSearchKey(key, admin) {
  const moves = { ArrowRight: 1, ArrowLeft: -1, ArrowDown: COLUMNS, ArrowUp: -COLUMNS };
  if (key in moves) {
    select(selected + moves[key]);
  } else if (key === "Enter") {
    if (shown[selected]) launchApp(shown[selected], admin);
  } else if (key === "Escape") {
    if ($search.value) {
      $search.value = "";
      filter();
    } else {
      closeLauncher();
    }
  } else {
    return false;
  }
  return true;
}

$search.addEventListener("keydown", (e) => {
  if (handleSearchKey(e.key, e.ctrlKey && e.shiftKey)) e.preventDefault();
});

// ---------- Actions ----------

function launchApp(app, admin = false) {
  closeLauncher(true);
  const cmd = admin ? invoke("launch_admin", { path: app.id }) : invoke("launch", { path: app.id });
  cmd.catch(console.error);
  setTimeout(refresh, 800);
}

function appMenu(app, x, y) {
  const key = (app.exe || app.id).toLowerCase();
  const pinned = config.pinned.some((p) => norm(p.path) === key);
  openMenu(
    [
      { title: app.name },
      { label: "Ouvrir", action: () => launchApp(app) },
      { label: "Exécuter en tant qu'administrateur", action: () => launchApp(app, true) },
      "-",
      { label: isFavorite(app) ? "Retirer des favoris" : "Ajouter aux favoris", action: () => toggleFavorite(app) },
      pinned
        ? {
            label: "Retirer du dock",
            action: () => {
              config.pinned = config.pinned.filter((p) => norm(p.path) !== key);
              saveConfig();
            },
          }
        : {
            label: "Garder dans le dock",
            action: () => {
              config.pinned.push({ name: app.name, path: app.exe || app.id, args: "", launch: app.id });
              saveConfig();
            },
          },
    ],
    x,
    y
  );
}

// Molette sur les catégories : défilement horizontal.
$cats.addEventListener("wheel", (e) => {
  if (Math.abs(e.deltaY) > Math.abs(e.deltaX)) {
    e.preventDefault();
    $cats.scrollLeft += e.deltaY;
  }
}, { passive: false });
