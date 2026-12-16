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

function renderBgApps(list) {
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
    b.title = app.name + "\nClic : ouvrir · Clic droit : quitter";
    const img = document.createElement("img");
    loadIcon(app.path, img);
    b.append(img);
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
    $bgapps.append(b);
  }
}

async function refreshBgApps() {
  const list = await invoke("background_apps").catch(() => []);
  if (!bgOpen) return;
  renderBgApps(list);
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
  const list = await invoke("background_apps").catch(() => []);
  if (!bgOpen) return;
  renderBgApps(list);
  $bgapps.hidden = false;
  placeBgApps();
  popIn($bgapps, $bgBtn);
}

function closeBgApps() {
  if (!bgOpen) return;
  bgOpen = false;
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
