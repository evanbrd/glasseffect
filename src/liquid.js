// Verre liquide (option) : le dock affiche, flouté, ce qui se trouve derrière lui,
// avec des bords qui grossissent et décalent l'image comme une lentille.
// La capture est petite (moitié de la taille ou moins) et lente au repos.

const LQ_PAD = 20; // marge capturée autour du dock (px CSS)
const LQ_BLUR_BLEED = 10; // débord de la couche floutée
let lqBusy = false;
let lqTimer = null;
let lqActive = false;

function liquidActive() {
  return !!config && config.liquid_glass && !tucked;
}

function liquidTargets() {
  return [$panel, $live].filter((el) => !el.hidden);
}

function ensureLiquidLayers(el) {
  let lq = el.querySelector(":scope > .lq");
  if (!lq) {
    lq = document.createElement("div");
    lq.className = "lq";
    lq.innerHTML = '<div class="lq-base"></div><div class="lq-rim"><div class="lq-rim-img"></div></div>';
    el.prepend(lq);
  }
  return lq;
}

const LQ_POPUPS = ["cc", "launcher", "calendar", "settings", "player", "bgapps"].map((id) => document.getElementById(id));
let lqPopupAt = 0;
let lqPopupEl = null;

// Place d'un élément sans son animation (un menu qui sort du dock est encore
// rétréci) : l'image peut ainsi être prise dès l'ouverture.
function layoutRect(el) {
  if (!el.classList.contains("popup")) return el.getBoundingClientRect();
  let left = 0, top = 0;
  for (let n = el; n; n = n.offsetParent) {
    left += n.offsetLeft;
    top += n.offsetTop;
  }
  return { left, top, right: left + el.offsetWidth, bottom: top + el.offsetHeight };
}

// Capture ce qu'il y a derrière `targets` et le pose en fond flouté de chacun.
async function liquidCapture(targets, coarse = false) {
  const rects = targets.map(layoutRect);
  const left = Math.max(0, Math.min(...rects.map((r) => r.left)) - LQ_PAD);
  const top = Math.max(0, Math.min(...rects.map((r) => r.top)) - LQ_PAD);
  const right = Math.min(window.innerWidth, Math.max(...rects.map((r) => r.right)) + LQ_PAD);
  const bottom = Math.min(window.innerHeight, Math.max(...rects.map((r) => r.bottom)) + LQ_PAD);
  const rect = { x: left, y: top, width: right - left, height: bottom - top };
  const url = await invoke("capture_behind", { rect, coarse });
  if (!url || !liquidActive()) return false;
  // Image identique à la précédente : rien à redessiner.
  if (url === "same") return targets.every((el) => el.querySelector(":scope > .lq"));
  const img = `url("${url}")`;
  const size = `${rect.width}px ${rect.height}px`;
  targets.forEach((el) => {
    const r = layoutRect(el);
    const lq = ensureLiquidLayers(el);
    const base = lq.firstElementChild;
    const rim = lq.querySelector(".lq-rim-img");
    base.style.backgroundImage = img;
    base.style.backgroundSize = size;
    base.style.backgroundPosition = `${rect.x - r.left + LQ_BLUR_BLEED}px ${rect.y - r.top + LQ_BLUR_BLEED}px`;
    rim.style.backgroundImage = img;
    rim.style.backgroundSize = size;
    rim.style.backgroundPosition = `${rect.x - r.left}px ${rect.y - r.top}px`;
  });
  return true;
}

async function liquidTick() {
  if (lqBusy || !liquidActive() || document.hidden) return;
  const targets = liquidTargets();
  if (!targets.length) return;
  lqBusy = true;
  try {
    if (await liquidCapture(targets)) setLiquidClass(true);
    // Le menu ouvert (lecteur, menu des apps…) : même verre, rafraîchi moins souvent.
    const popup = LQ_POPUPS.find((el) => el && !el.hidden && !el.classList.contains("pop-out"));
    if (popup && lqActive && (popup !== lqPopupEl || performance.now() - lqPopupAt > 900)) {
      await liquidPopupNow(popup);
    }
    if (!popup) lqPopupEl = null;
  } catch (e) {
    console.error(e);
  }
  lqBusy = false;
}

// Ouverture d'un menu : son verre est capturé tout de suite, sans attendre.
let lqPopupBusy = false;
async function liquidPopupNow(popup) {
  if (lqPopupBusy || !lqActive || !liquidActive()) return;
  lqPopupBusy = true;
  try {
    if (await liquidCapture([popup], true)) {
      lqPopupEl = popup;
      lqPopupAt = performance.now();
    }
  } catch (e) {
    console.error(e);
  }
  lqPopupBusy = false;
}

function setLiquidClass(on) {
  if (lqActive === on) return;
  lqActive = on;
  document.body.classList.toggle("liquid", on);
  // Le verre de Windows n'est plus utile sous le dock : le verre liquide le remplace.
  lastPanel = lastLive = lastPopup = "";
  reportLayout();
}

// Plus d'images par seconde seulement quand la souris est sur le dock.
function liquidLoop() {
  clearTimeout(lqTimer);
  if (!liquidActive()) {
    setLiquidClass(false);
    lqTimer = setTimeout(liquidLoop, 500);
    return;
  }
  liquidTick();
  lqTimer = setTimeout(liquidLoop, hovering || pointerInside ? 80 : 400);
}

liquidLoop();
