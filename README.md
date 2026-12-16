# GlassEffect

Un dock en verre pour Windows 11, qui remplace la barre des tâches. Projet personnel.

## Ce que fait la version actuelle

- Un dock centré en bas de l'écran, avec un vrai flou (acrylique Windows) et des reflets de verre.
- Les apps épinglées, puis les apps ouvertes, avec un point sous celles qui tournent.
- Effet loupe au survol, petit rebond au lancement.
- Clic : ouvre l'app, la ramène devant, passe à sa fenêtre suivante, ou la réduit.
- Clic droit sur une icône : liste des fenêtres, nouvelle fenêtre, garder/retirer du dock, fermer.
- Glisser une icône épinglée pour changer l'ordre.
- Clic droit sur le fond du dock : cacher/afficher la barre des tâches Windows, quitter.
- Menu des apps (bouton à gauche du dock, ou touche Windows seule) : toutes les apps du PC,
  apps du Store comprises, recherche instantanée, flèches + Entrée, Échap pour fermer,
  clic droit pour épingler ou lancer en administrateur. Les raccourcis Win+E, Win+D… restent normaux.
- Centre de contrôle (bouton à droite du dock, à côté de l'horloge) :
  Wi-Fi, Bluetooth, musique en cours, luminosité, volume avec bouton muet,
  raccourci pour choisir la sortie audio, volume par app dans un menu déroulant,
  capture d'écran, Paramètres, verrouiller, veille, redémarrer et éteindre (avec confirmation).
- Calendrier au clic sur l'horloge : mois précédent/suivant (flèches ou molette),
  numéros de semaine, clic sur le mois pour revenir à aujourd'hui.
- Musique à gauche du dock : pastille de verre avec pochette (qui tourne pendant la lecture),
  titre, artiste, précédent / lecture-pause / suivant. Marche avec Spotify, les navigateurs, etc.
  Un clic sur la pastille ouvre le grand lecteur : grande pochette, titre, artiste, album,
  barre de progression (clic ou glisser pour avancer), temps écoulé/restant, commandes,
  et volume de l'app qui joue.
- Réglages (clic droit sur le dock → Réglages…) : taille des icônes, effet loupe, verre sombre
  ou clair, masquage automatique du dock (il revient quand la souris touche le bas de l'écran), barre des tâches, touche Windows, musique, lancement au démarrage. Ils s'ouvrent
  aussi en accueil au premier lancement.
- La barre des tâches Windows est cachée tant que le dock tourne et revient quand on le quitte.
  Si on choisit de la garder, elle peut passer en verre (option dans les réglages).

Les réglages sont dans `%APPDATA%\com.evanbrd.glasseffect\config.json`.

## Consommation

Le dock est fait pour se faire oublier :
- une seule vue web (l'interface) ; les trois verres sont de simples fenêtres floutées par Windows ;
- verre liquide (option, activé par défaut) : petite capture, en demi-taille, de ce qui est derrière
  le dock, 4 fois par seconde au repos et 12 fois quand la souris est dessus ; arrêtée quand le
  dock est masqué ou en plein écran. Le dock est exclu de ses propres captures, sauf pendant
  une capture d'écran de l'utilisateur (Impr. écran, Win+Maj+S) pour qu'il y apparaisse ;
- la liste des fenêtres est mise à jour quand Windows signale un changement, pas en boucle ;
- la souris n'est surveillée finement que près du dock ;
- en plein écran (jeu, vidéo), le dock se cache et se met en veille ;
- pas d'animation en continu, rien qui tourne en arrière-plan quand les menus sont fermés.

## Installer sans rien compiler

Chaque push lance l'action **Build Windows** sur GitHub. Ouvre la dernière exécution dans l'onglet
*Actions*, télécharge l'artefact **GlassEffect-installeur** et lance le `.exe`.

## Compiler soi-même

Il faut [Rust](https://rustup.rs), [Node.js](https://nodejs.org) et les
[prérequis Tauri pour Windows](https://tauri.app/start/prerequisites/) (outils C++ de Visual Studio).

```powershell
npm install
npm run dev     # lance le dock en mode développement
npm run build   # crée l'installeur dans src-tauri\target\release\bundle\nsis
```

## Organisation du code

- `src/` : l'interface (HTML, CSS, JavaScript sans framework).
- `src-tauri/src/main.rs` : démarrage, fenêtres, commandes appelées par l'interface.
- `src-tauri/src/win/` : appels à Windows (fenêtres ouvertes, icônes, barre des tâches, verre).

## Prochaines étapes

Les idées d'Evan, au fur et à mesure.
