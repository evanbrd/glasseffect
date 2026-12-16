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

function filter() {
  const q = fold($search.value.trim());
  if (!q) {
    shown = allApps;
  } else {
    shown = allApps
      .map((a) => {
        const n = fold(a.name);
        let score = -1;
        if (n.startsWith(q)) score = 0;
        else if (n.split(/[\s\-_.]+/).some((w) => w.startsWith(q))) score = 1;
        else if (n.includes(q)) score = 2;
        return { a, score };
      })
      .filter((x) => x.score >= 0)
      .sort((x, y) => x.score - y.score || x.a.name.localeCompare(y.a.name, "fr"))
      .map((x) => x.a);
  }
  selected = 0;
  renderGrid();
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

function renderGrid() {
  iconObserver.disconnect();
  $grid.replaceChildren();
  $empty.hidden = shown.length > 0 || allApps.length === 0;
  shown.forEach((app, i) => {
    const b = document.createElement("button");
    b.className = "app" + (i === selected ? " selected" : "");
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    img.dataset.path = app.id;
    const name = document.createElement("span");
    name.textContent = app.name;
    b.append(img, name);
    b.title = app.name;
    b.addEventListener("click", () => launchApp(app));
    // Glisser une app sur le dock pour l'y garder.
    b.draggable = true;
    b.addEventListener("dragstart", (e) => {
      e.dataTransfer.effectAllowed = "copy";
      e.dataTransfer.setData("text/ge-app", JSON.stringify({ name: app.name, path: app.exe || app.id }));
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
  $grid.scrollTop = 0;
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
              config.pinned.push({ name: app.name, path: app.exe || app.id, args: "" });
              saveConfig();
            },
          },
    ],
    x,
    y
  );
}
