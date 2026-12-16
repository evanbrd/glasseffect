// Grand lecteur : s'ouvre au clic sur la pastille musique.

const $player = document.getElementById("player");
let playerOpen = false;
let playerTimer = null;
let tickTimer = null;
let pm = null; // dernier état média
let seeking = false;
let volumeTarget = null; // { path } pour le volume de l'app, ou null pour le volume général

$player.innerHTML = `
  <div class="pl-source"><span class="pl-dot"></span><span class="pl-app"></span></div>
  <div class="pl-main">
    <div class="pl-cover"></div>
    <div class="pl-text">
      <div class="pl-title"></div>
      <div class="pl-artist"></div>
      <div class="pl-album"></div>
    </div>
  </div>
  <div class="pl-progress">
    <div class="pl-bar"><div class="pl-fill"></div><div class="pl-knob"></div></div>
    <div class="pl-times"><span class="pl-elapsed">0:00</span><span class="pl-remaining">-0:00</span></div>
  </div>
  <div class="pl-controls">
    <button data-act="previous" title="Précédent">${ICONS.prev}</button>
    <button data-act="toggle" class="pl-play" title="Lecture / pause">${ICONS.play}</button>
    <button data-act="next" title="Suivant">${ICONS.next}</button>
  </div>
  <div class="pl-volume">
    <span class="pl-vol-icon">${ICONS.speaker}</span>
    <input type="range" min="0" max="100" step="1" />
  </div>
`;

const p$ = (sel) => $player.querySelector(sel);

const fmt = (ms) => {
  const t = Math.max(0, Math.round(ms / 1000));
  return Math.floor(t / 60) + ":" + String(t % 60).padStart(2, "0");
};

function playerRect() {
  if (!playerOpen) return null;
  const r = $player.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

function placePlayer() {
  const l = $live.getBoundingClientRect();
  $player.style.left = Math.max(8, l.left) + "px";
  $player.style.bottom = popupBottom() + "px";
  reportLayout();
}

// Position actuelle, en tenant compte du temps écoulé depuis le dernier relevé.
function currentPosition() {
  if (!pm || !pm.duration_ms) return 0;
  let pos = pm.position_ms;
  if (pm.playing && pm.updated_ms > 0) pos += Date.now() - pm.updated_ms;
  return Math.min(Math.max(pos, 0), pm.duration_ms);
}

function drawProgress(pos) {
  const d = pm && pm.duration_ms;
  const ratio = d ? pos / d : 0;
  p$(".pl-fill").style.width = ratio * 100 + "%";
  p$(".pl-knob").style.left = ratio * 100 + "%";
  p$(".pl-elapsed").textContent = fmt(pos);
  p$(".pl-remaining").textContent = d ? "-" + fmt(d - pos) : "";
  p$(".pl-progress").classList.toggle("unknown", !d);
}

async function refreshPlayer() {
  let m = null;
  try {
    m = await invoke("media_state");
  } catch {}
  if (!m) {
    closePlayer();
    return;
  }
  pm = m;
  p$(".pl-app").textContent = m.source || "Musique";
  p$(".pl-title").textContent = m.title;
  p$(".pl-artist").textContent = m.artist;
  p$(".pl-album").textContent = m.album;
  p$(".pl-album").hidden = !m.album || m.album === m.title;
  const cover = p$(".pl-cover");
  if (m.cover) {
    if (cover.dataset.src !== m.cover) {
      cover.dataset.src = m.cover;
      cover.style.backgroundImage = `url("${m.cover}")`;
      cover.innerHTML = "";
    }
  } else if (cover.dataset.src !== "") {
    cover.dataset.src = "";
    cover.style.backgroundImage = "";
    cover.innerHTML = ICONS.note;
  }
  p$(".pl-play").innerHTML = m.playing ? ICONS.pause : ICONS.play;
  $player.classList.toggle("playing", m.playing);
  if (!seeking) drawProgress(currentPosition());
  refreshPlayerVolume();
}

// Volume de l'app qui joue (Spotify…), ou volume général si on ne la trouve pas.
async function refreshPlayerVolume() {
  if (busy.has("player-vol")) return;
  const input = p$(".pl-volume input");
  try {
    const key = pm && pm.source_key;
    const apps = key ? await invoke("app_volumes") : [];
    const app = apps.find((a) => a.path && (a.path.endsWith("\\" + key + ".exe") || a.path.includes(key)));
    if (app) {
      volumeTarget = { path: app.path };
      setRange(input, Math.round((app.muted ? 0 : app.volume) * 100));
      p$(".pl-volume").title = "Volume de " + (pm.source || "l'app");
    } else {
      volumeTarget = null;
      const s = await invoke("control_state");
      if (s.audio) setRange(input, Math.round((s.audio.muted ? 0 : s.audio.volume) * 100));
      p$(".pl-volume").title = "Volume général";
    }
  } catch {}
}

const sendPlayerVolume = throttle((v) => {
  if (volumeTarget) invoke("set_app_volume", { path: volumeTarget.path, volume: v / 100, muted: false });
  else invoke("set_volume", { value: v / 100 });
}, 60);
bindSlider(p$(".pl-volume input"), "player-vol", sendPlayerVolume);

// Barre de progression : clic ou glisser pour se déplacer dans le morceau.
(function setupSeek() {
  const bar = p$(".pl-bar");
  const posAt = (e) => {
    const r = bar.getBoundingClientRect();
    return Math.min(1, Math.max(0, (e.clientX - r.left) / r.width)) * (pm ? pm.duration_ms : 0);
  };
  bar.addEventListener("pointerdown", (e) => {
    if (!pm || !pm.duration_ms) return;
    seeking = true;
    bar.setPointerCapture(e.pointerId);
    drawProgress(posAt(e));
  });
  bar.addEventListener("pointermove", (e) => seeking && drawProgress(posAt(e)));
  bar.addEventListener("pointerup", async (e) => {
    if (!seeking) return;
    const pos = posAt(e);
    drawProgress(pos);
    pm.position_ms = pos;
    pm.updated_ms = Date.now();
    await invoke("media_seek", { positionMs: Math.round(pos) }).catch(console.error);
    seeking = false;
    setTimeout(refreshPlayer, 400);
  });
})();

for (const b of $player.querySelectorAll(".pl-controls button")) {
  b.addEventListener("click", async () => {
    await invoke("media_control", { action: b.dataset.act }).catch(console.error);
    setTimeout(refreshPlayer, 300);
    setTimeout(refreshLive, 350);
  });
}

function openPlayer() {
  if (menuOpen) closeMenu();
  if (typeof closeControl === "function") closeControl();
  if (typeof closeLauncher === "function") closeLauncher();
  if (typeof closeCalendar === "function") closeCalendar();
  if (typeof closeBgApps === "function") closeBgApps();
  if (typeof closeSettings === "function") closeSettings();
  unmagnify();
  playerOpen = true;
  $player.hidden = false;
  $live.classList.add("active");
  placePlayer();
  popIn($player, $live);
  refreshPlayer();
  playerTimer = setInterval(refreshPlayer, 2000);
  // Le temps avance tout seul entre deux relevés, sans rien demander à Windows.
  tickTimer = setInterval(() => !seeking && pm && pm.playing && drawProgress(currentPosition()), 500);
}

function closePlayer() {
  if (!playerOpen) return;
  playerOpen = false;
  popOut($player);
  $live.classList.remove("active");
  clearInterval(playerTimer);
  clearInterval(tickTimer);
  reportLayout();
}

$live.addEventListener("click", (e) => {
  if (e.target.closest(".live-btns")) return;
  playerOpen ? closePlayer() : openPlayer();
});

document.addEventListener("mousedown", (e) => {
  if (playerOpen && !$player.contains(e.target) && !$live.contains(e.target)) closePlayer();
});
