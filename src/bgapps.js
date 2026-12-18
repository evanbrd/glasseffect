// Flèche du dock : les apps qui tournent en arrière-plan (réduites dans la zone de
// notification, comme Discord ou Steam). Clic = rouvrir l'app, clic droit = la quitter.

const $bgapps = document.getElementById("bgapps");
const $bgBtn = document.getElementById("bg-btn");
let bgOpen = false;
$bgBtn.innerHTML = ICONS.chevronUp;

function bgappsRect() {
  if (!bgOpen) return null;
  const r = $bgapps.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

function placeBgApps() {
  const b = $bgBtn.getBoundingClientRect();
  const w = $bgapps.offsetWidth;
  const left = b.left + b.width / 2 - w / 2;
  $bgapps.style.left = Math.max(8, Math.min(left, window.innerWidth - w - 8)) + "px";
  $bgapps.style.bottom = popupBottom() + "px";
  reportLayout();
}

// Icônes de la zone de notification (envoyées par les apps elles-mêmes) ;
// à défaut, les apps ouvertes sans fenêtre visible.
async function loadBgList() {
  const tray = await invoke("tray_icons").catch(() => []);
  if (tray.length) return { tray: true, list: tray };
  return { tray: false, list: await invoke("background_apps").catch(() => []) };
}

function renderBgApps({ tray, list }) {
  $bgapps.replaceChildren();
  if (!list.length) {
    const e = document.createElement("div");
    e.className = "bg-empty";
    e.textContent = "Aucune app en arrière-plan";
    $bgapps.append(e);
    return;
  }
  for (const app of list) {
    const b = document.createElement("button");
    b.className = "bg-app";
    const img = document.createElement("img");
    b.append(img);
    if (tray) {
      b.title = app.tip || "";
      // Icône nette de l'app (celle de la zone de notification est en 16 px, floue) ;
      // à défaut, l'image envoyée par l'app.
      if (app.image) img.src = app.image;
      if (app.path) {
        if (icons.has(app.path)) img.src = icons.get(app.path);
        else
          invoke("get_icon", { path: app.path })
            .then((url) => {
              icons.set(app.path, url);
              img.src = url;
            })
            .catch(() => {});
      }
      const send = (button, e) => {
        const r = b.getBoundingClientRect();
        const x = e && e.clientX ? e.clientX : r.left + r.width / 2;
        const y = e && e.clientY ? e.clientY : r.top;
        invoke("tray_click", { id: app.id, button, x, y }).catch(console.error);
      };
      // Clic = comme un clic sur l'icône dans la barre de Windows ; clic droit = menu de l'app.
      b.addEventListener("click", (e) => {
        send(e.detail >= 2 ? "double" : "left", e);
        if (e.detail >= 2) closeBgApps();
      });
      b.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        send("right", e);
      });
    } else {
      b.title = app.name + "\nClic : ouvrir · Clic droit : quitter";
      loadIcon(app.path, img);
      b.addEventListener("click", () => {
        invoke("launch", { path: app.path }).catch(console.error);
        closeBgApps();
      });
      b.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        e.stopPropagation();
        b.classList.add("quitting");
        invoke("quit_background_app", { path: app.path })
          .then(() => setTimeout(refreshBgApps, 400))
          .catch(console.error);
      });
    }
    $bgapps.append(b);
  }
}

async function refreshBgApps() {
  const data = await loadBgList();
  if (!bgOpen) return;
  renderBgApps(data);
  placeBgApps();
}

async function openBgApps() {
  if (menuOpen) closeMenu();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeLauncher === "function") closeLauncher();
  if (typeof closeCalendar === "function") closeCalendar();
  if (typeof closeSettings === "function") closeSettings();
  if (typeof closePlayer === "function") closePlayer();
  unmagnify();
  bgOpen = true;
  $bgBtn.classList.add("active");
  const data = await loadBgList();
  if (!bgOpen) return;
  renderBgApps(data);
  bgSig = JSON.stringify(data.list.map((a) => a.id || a.path));
  $bgapps.hidden = false;
  placeBgApps();
  popIn($bgapps, $bgBtn);
  // Une app quittée depuis son menu disparaît tout de suite de la liste.
  clearInterval(bgTimer);
  bgTimer = setInterval(refreshBgSilently, 1000);
}

let bgTimer = null;
let bgSig = "";
async function refreshBgSilently() {
  if (!bgOpen) return clearInterval(bgTimer);
  const data = await loadBgList();
  const sig = JSON.stringify(data.list.map((a) => a.id || a.path));
  if (sig === bgSig || !bgOpen) return;
  bgSig = sig;
  renderBgApps(data);
  placeBgApps();
}

function closeBgApps() {
  if (!bgOpen) return;
  bgOpen = false;
  clearInterval(bgTimer);
  bgSig = "";
  $bgBtn.classList.remove("active");
  if (!$bgapps.hidden) popOut($bgapps);
  reportLayout();
}

$bgBtn.addEventListener("click", (e) => {
  e.stopPropagation();
  bgOpen ? closeBgApps() : openBgApps();
});

document.addEventListener("mousedown", (e) => {
  if (bgOpen && !$bgapps.contains(e.target) && !$bgBtn.contains(e.target)) closeBgApps();
});
