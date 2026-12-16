// Calendrier : s'ouvre au clic sur l'horloge.

const $calendar = document.getElementById("calendar");
const $clockEl = document.getElementById("clock");
let calendarOpen = false;
let shownMonth = null; // premier jour du mois affiché

$calendar.innerHTML = `
  <div class="cal-today">
    <div class="cal-big"></div>
    <div class="cal-full"></div>
  </div>
  <div class="cal-head">
    <button class="cal-nav" data-step="-1" title="Mois précédent">${ICONS.chevronLeft}</button>
    <button class="cal-month" title="Revenir à aujourd'hui"></button>
    <button class="cal-nav" data-step="1" title="Mois suivant">${ICONS.chevron}</button>
  </div>
  <div class="cal-grid"></div>
`;

const capitalize = (s) => s.charAt(0).toUpperCase() + s.slice(1);

// Numéro de semaine ISO (lundi = premier jour).
function isoWeek(d) {
  const t = new Date(Date.UTC(d.getFullYear(), d.getMonth(), d.getDate()));
  const day = t.getUTCDay() || 7;
  t.setUTCDate(t.getUTCDate() + 4 - day);
  const yearStart = new Date(Date.UTC(t.getUTCFullYear(), 0, 1));
  return Math.ceil(((t - yearStart) / 86400000 + 1) / 7);
}

function renderCalendar() {
  const today = new Date();
  $calendar.querySelector(".cal-big").textContent = today.toLocaleTimeString("fr-FR", {
    hour: "2-digit",
    minute: "2-digit",
  });
  $calendar.querySelector(".cal-full").textContent = capitalize(
    today.toLocaleDateString("fr-FR", { weekday: "long", day: "numeric", month: "long", year: "numeric" })
  );
  $calendar.querySelector(".cal-month").textContent = capitalize(
    shownMonth.toLocaleDateString("fr-FR", { month: "long", year: "numeric" })
  );

  const grid = $calendar.querySelector(".cal-grid");
  grid.replaceChildren();
  const corner = document.createElement("span");
  corner.className = "cal-wk head";
  corner.textContent = "S.";
  grid.append(corner);
  for (const d of ["L", "M", "M", "J", "V", "S", "D"]) {
    const h = document.createElement("span");
    h.className = "cal-dow";
    h.textContent = d;
    grid.append(h);
  }

  const offset = (shownMonth.getDay() + 6) % 7; // lundi = 0
  const start = new Date(shownMonth.getFullYear(), shownMonth.getMonth(), 1 - offset);
  for (let week = 0; week < 6; week++) {
    const monday = new Date(start.getFullYear(), start.getMonth(), start.getDate() + week * 7);
    const wk = document.createElement("span");
    wk.className = "cal-wk";
    wk.textContent = isoWeek(monday);
    grid.append(wk);
    for (let i = 0; i < 7; i++) {
      const d = new Date(monday.getFullYear(), monday.getMonth(), monday.getDate() + i);
      const cell = document.createElement("span");
      cell.className = "cal-day";
      if (d.getMonth() !== shownMonth.getMonth()) cell.classList.add("other");
      if (i >= 5) cell.classList.add("weekend");
      if (d.toDateString() === today.toDateString()) cell.classList.add("today");
      cell.textContent = d.getDate();
      grid.append(cell);
    }
  }
}

function calendarRect() {
  if (!calendarOpen) return null;
  const r = $calendar.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

function placeCalendar() {
  const p = $panel.getBoundingClientRect();
  const w = $calendar.offsetWidth;
  $calendar.style.left = Math.max(8, Math.min(p.right - w, window.innerWidth - w - 8)) + "px";
  $calendar.style.bottom = popupBottom() + "px";
  reportLayout();
}

function openCalendar() {
  if (menuOpen) closeMenu();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeLauncher === "function") closeLauncher();
  if (typeof closeSettings === "function") closeSettings();
  if (typeof closePlayer === "function") closePlayer();
  if (typeof closeBgApps === "function") closeBgApps();
  unmagnify();
  const now = new Date();
  shownMonth = new Date(now.getFullYear(), now.getMonth(), 1);
  calendarOpen = true;
  $calendar.hidden = false;
  $clockEl.classList.add("active");
  renderCalendar();
  placeCalendar();
  popIn($calendar, $clockEl);
}

function closeCalendar() {
  if (!calendarOpen) return;
  calendarOpen = false;
  popOut($calendar);
  $clockEl.classList.remove("active");
  reportLayout();
}

$clockEl.addEventListener("click", (e) => {
  e.stopPropagation();
  calendarOpen ? closeCalendar() : openCalendar();
});

document.addEventListener("mousedown", (e) => {
  if (calendarOpen && !$calendar.contains(e.target) && !$clockEl.contains(e.target)) closeCalendar();
});

for (const b of $calendar.querySelectorAll(".cal-nav")) {
  b.addEventListener("click", () => {
    shownMonth = new Date(shownMonth.getFullYear(), shownMonth.getMonth() + Number(b.dataset.step), 1);
    renderCalendar();
  });
}

$calendar.querySelector(".cal-month").addEventListener("click", () => {
  const now = new Date();
  shownMonth = new Date(now.getFullYear(), now.getMonth(), 1);
  renderCalendar();
});

// Molette : changer de mois.
$calendar.addEventListener("wheel", (e) => {
  e.preventDefault();
  shownMonth = new Date(shownMonth.getFullYear(), shownMonth.getMonth() + (e.deltaY > 0 ? 1 : -1), 1);
  renderCalendar();
});

setInterval(() => calendarOpen && renderCalendar(), 20000);
