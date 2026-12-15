// Musique en cours, dans une petite pastille de verre à gauche du dock.

const $live = document.getElementById("live");
const $liveCover = $live.querySelector(".live-cover");
const [$livePrev, $liveToggle, $liveNext] = $live.querySelectorAll(".live-btns button");
$livePrev.innerHTML = ICONS.prev;
$liveNext.innerHTML = ICONS.next;
$liveToggle.innerHTML = ICONS.play;

let liveMedia = null;

function liveRect() {
  if ($live.hidden) return null;
  const r = $live.getBoundingClientRect();
  return { x: r.left, y: r.top, width: r.width, height: r.height };
}

function placeLive() {
  if ($live.hidden) return;
  const p = $panel.getBoundingClientRect();
  $live.style.height = p.height + "px";
  $live.style.right = window.innerWidth - p.left + 10 + "px";
  $live.style.bottom = window.innerHeight - p.bottom + "px";
}

async function refreshLive() {
  let media = null;
  try {
    media = await invoke("media_state");
  } catch {}
  if (config && !config.show_live) media = null;
  liveMedia = media;
  $live.hidden = !media;
  if (media) {
    $live.querySelector("b").textContent = media.title;
    $live.querySelector("small").textContent = media.artist;
    $live.title = media.artist ? `${media.title} · ${media.artist}` : media.title;
    $live.classList.toggle("playing", media.playing);
    $liveToggle.innerHTML = media.playing ? ICONS.pause : ICONS.play;
    if (media.cover) {
      if ($liveCover.dataset.src !== media.cover) {
        $liveCover.dataset.src = media.cover;
        $liveCover.style.backgroundImage = `url("${media.cover}")`;
        $liveCover.innerHTML = "";
      }
    } else if ($liveCover.dataset.src !== "") {
      $liveCover.dataset.src = "";
      $liveCover.style.backgroundImage = "";
      $liveCover.innerHTML = ICONS.note;
    }
  }
  placeLive();
  reportLayout();
}

for (const b of $live.querySelectorAll(".live-btns button")) {
  b.addEventListener("click", async (e) => {
    e.stopPropagation();
    await invoke("media_control", { action: b.dataset.act }).catch(console.error);
    setTimeout(refreshLive, 300);
  });
}

// Le dock change de largeur (loupe, apps ouvertes) : la pastille le suit.
new ResizeObserver(() => {
  placeLive();
  reportLayout();
}).observe($panel);

refreshLive();
setInterval(refreshLive, 2000);
