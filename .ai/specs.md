# Specs fonctionnelles

## Glossaire
- **Loadout** (FR : « Loadout » ou « équipement ») : configuration complète pour un jeu (bindings, DPI, RGB, fenêtres associées). Règle : 1 jeu = 1 Loadout. Un Loadout « Défaut » sert au bureau.
- **Binding** : bouton physique → Action, avec un label.
- **Action** : ce qui se passe quand on appuie sur le bouton.

## Matériel
- 19 entrées physiques : clic gauche, clic droit (**jamais remappables**), et 17 remappables : 12 boutons latéraux, molette haut/bas/clic, DPI+/DPI−. Pas de bouton de profil (vérifié étape 1).
- `dpi_up` = bouton DPI **avant** (le plus proche de la molette), `dpi_down` = bouton **arrière**. Molette haut/bas : acceptées par le format mais non appliquées (pointeur jamais capturé, D38) ; la CLI les refuse.
- Key Slider : bloc latéral déplaçable mécaniquement, aucun impact logiciel.
- Interfaces et codes émis : voir `protocol.md`. Les boutons latéraux émettent `KEY_1`…`KEY_EQUAL` sur un nœud evdev « Keyboard » distinct du pointeur : on peut le grab sans bloquer le pointeur. DPI± et le clic molette passent par le mode logiciel quand ils sont remappés (D38). Un bouton sans binding garde son comportement d'origine, rejoué par ADDR s'il est intercepté.

## Binding
- Boutons (clés TOML et CLI) : `side_1`…`side_12`, `wheel_click`, `wheel_up`, `wheel_down`, `dpi_up`, `dpi_down` (`left`/`right` existent mais sont refusés à la validation). Bouton sans binding = comportement d'origine ; un binding `Default` sert à garder un label sur un bouton laissé d'origine.
- `label` : texte libre (ex. « Grenade »), 64 caractères max., affiché dans l'UI.
- CLI : `addr bind <bouton> <action> [--label] [--loadout] [--mode] [--delay]`, `addr unbind <bouton>` (syntaxe : `addr bind --help`).
- Actions (liste extensible) :
  - `Key` : une touche clavier, avec modificateurs éventuels (Ctrl, Shift, Alt, Super).
  - `MouseButton` : n'importe quel bouton souris, y compris clic gauche ou droit placé sur un autre bouton.
  - `Sequence` : liste de pas `{press|release|tap, key|button, delay_ms}`. Modes : une fois, répéter tant que le bouton est maintenu, bascule on/off, N fois.
  - `DpiUp`, `DpiDown` (bornés), `DpiCycle` (boucle), `DpiShift` (sniper, DPI temporaire tant que le bouton est maintenu ; sans valeur : `sniper` du Loadout, sinon palier sniper de la souris). Valeurs actives seulement.
  - `LoadoutNext`, `LoadoutPrev`, `LoadoutSet(id)`.
  - `Exec` : programme + arguments, lancé à chaque appui sans shell (pas de `|`, `&&`, `$VAR` ; `~/` remplacé par le dossier personnel). Saisi en une ligne (guillemets pour les espaces). Un Loadout importé qui en contient est confirmé avant l'écriture (GUI : liste des commandes ; CLI : `--allow-commands`).
  - `Disabled`, `Default` (comportement d'origine).

## Layouts clavier (critique)
- Les touches sont stockées en **position physique** (keycode evdev, ex. `KEY_Q`), jamais en caractère. Une touche de jeu correspond à une position (les jeux lisent les scancodes).
- L'affichage traduit cette position dans le layout actif via `xkbcommon`. Exemple : `KEY_Q` s'affiche « A » en AZERTY et « Q » en QWERTY.
- Saisie dans l'UI : « appuyer sur la touche » (capture du keycode) ou choix dans un clavier visuel rendu selon le layout actif.
- Détection du layout (D26) : réglage manuel s'il existe (`addr layout set`, prioritaire), sinon KDE (D-Bus `org.kde.keyboard`, puis `kxkbrc`), `XKB_DEFAULT_*`, `localectl`, et `us` en dernier. Suivi à chaud des changements KDE. Notation : `fr`, `de(nodeadkeys)` (ou `fr:bepo`).
- Une séquence de type « texte » convertit chaque caractère en keycode + modificateurs selon le layout actif au moment de l'exécution ; un caractère sans touche directe passe par une touche morte (« ê » = `^` puis `e`, D27). Caractère impossible : erreur claire.
- Tests obligatoires : AZERTY fr, QWERTY us, QWERTZ de.

## DPI et capteur
- Section `[dpi]` optionnelle du Loadout ; tout réglage absent garde celui de la souris. Paliers 1 à 5 (100 à 18000 par 50, X et Y séparables), couleur de l'indicateur par palier (absente = celle de la souris), palier de départ, sniper (DPI de `dpi_shift` sans valeur), lift 1–5, angle snap.
- Appliqué en valeurs actives par le démon à chaque branchement/changement de Loadout ; réglages d'origine rendus pour un Loadout sans `[dpi]` et à l'arrêt (D46).
- CLI : `addr dpi [show|stages|start|sniper|lift|snap|reset] [--loadout ID]` ; `none` remet un réglage à celui de la souris. GUI : page DPI (`ui.md`), sans DPI X/Y séparés.
- Polling rate : réglage **global** (`config.toml`), 125/250/500/1000 Hz, `addr polling [show|set|unset]` ; un changement reconnecte la souris (~1 s, D47).

## RGB
- Zones (`Zone`) : `front` (avant), `wheel` (molette), `dpi` (indicateur DPI), `side` (bloc latéral), `logo`. Effets (`Lighting`, extensible) : `static` (couleur, intensité `brightness` 0–100 %, omise à 100) et `off`. L'intensité assombrit la couleur envoyée (proportionnelle, logicielle : tous modèles) ; une nouvelle couleur garde l'intensité de la zone, un import la remet à 100 %. Pas d'effet animé : la souris n'en expose aucun, et le démon n'anime pas (D62).
- Toujours des couleurs fixes, appliquées en valeurs actives par le démon (D78). Section `[rgb]` optionnelle du Loadout. Absente ou vide : couleurs enregistrées dans la souris (propriété D-Bus `MouseLighting`, blanc si illisibles). Présente : zone absente = éteinte, sauf `dpi` = couleur du palier courant. Modifier une zone d'un Loadout sans `[rgb]` part des couleurs qu'il affiche.
- Importer depuis la souris : recopie les 4 couleurs enregistrées dans le Loadout (`dpi` inchangé). Enregistrer dans la souris (`SaveLighting`) : écrit les couleurs du Loadout en mémoire (sans `dpi`, assombries selon l'intensité), puis le démon réapplique. 1b8b seulement ; démon arrêté, les zones animées par le profil iCUE gardent leur animation (seules les zones fixes prennent les couleurs enregistrées).
- CLI : `addr rgb [show|set ZONE|all COULEUR|off|brightness ZONE|all POURCENT|unset ZONE|all|import|save] [--loadout ID]` ; `all` = toutes les zones sauf `dpi` ; `save` passe par le démon s'il tourne, sinon écrit directement.

## Détection de fenêtre (très important)
- Chaque Loadout porte une liste de règles `window_classes` (D49) : texte comparé à la classe de la fenêtre (`resourceClass` ou `resourceName`), `match = "exact"` (défaut) ou `"contains"`, `case_sensitive` (faux par défaut). Quand la fenêtre active correspond, le Loadout est appliqué ; en la quittant (autre fenêtre sans règle, bureau vide), le Loadout choisi à la main revient (D51), ou le **Loadout de repli** s'il est réglé (`fallback_loadout`, qui devient alors le Loadout de base ; un choix manuel hors jeu reste en place d'une fenêtre à l'autre). Option `notifications` : une bulle du bureau (nom du Loadout, classe de la fenêtre) à chaque changement dû à la fenêtre. Une règle exacte l'emporte sur « contient », puis l'ordre des identifiants.
- Un choix manuel pendant qu'une règle s'applique est temporaire : il dure jusqu'au changement de fenêtre. Hors règle, il devient le Loadout de base (enregistré).
- Sous Wayland, seul le compositeur connaît la fenêtre active. Backend KDE : script KWin chargé par `addrd` (D50), qui appelle `WindowActivated` sur `windowActivated`. GNOME (45+) : extension Shell installée par le paquet et activée par `addrd` (visible après une reconnexion), qui appelle `WindowActivated` sur `notify::focus-window`. Hyprland : événements `activewindow` de `.socket2.sock`. Sway : IPC `subscribe` `window`/`workspace`. Ce sont des événements, pas du polling. Panneaux, menus et notifications sont ignorés. Backend futur (trait `WindowWatcher`) : X11.
- CLI : `addr window [current [--next]|watch|list|add|rm]` (`add [CLASSE] [--next] [--contains] [--case-sensitive] [--loadout ID]`).
- Changer de Loadout = recharger le moteur logiciel en mémoire (instantané). Les écritures en mémoire interne ne se font qu'au changement de Loadout, pas à chaque frappe, et seulement si les données diffèrent, pour limiter l'usure.

## Loadouts
- CRUD, duplication, renommage, Loadout actif. Nom unique (insensible à la casse), 64 caractères max. « Défaut » toujours présent, non supprimable.
- Fichier (v3 ; v1 lu sans changement, `pinned = true` d'un v2 devient `favorite = true`) :
  ```toml
  schema_version = 3
  name = "Counter-Strike 2"
  favorite = true                                                     # optionnel : favori (en tête des listes)
  window_classes = ["cs2", { class = "steam_app_730", match = "contains", case_sensitive = true }]   # chaîne = exact, casse ignorée
  [bindings.side_1]
  label = "Grenade"
  action = { type = "key", key = "KEY_G", modifiers = ["ctrl"] }   # ctrl shift alt alt_gr super
  [bindings.side_2]
  action = { type = "sequence", mode = "while_held", steps = [      # once while_held toggle { times = N }
    { action = "tap", key = "KEY_E", delay_ms = 50 },                # press release tap ; key ou button
  ] }
  [bindings.dpi_down]
  action = { type = "dpi_shift", dpi = 400 }                          # sans dpi : sniper ci-dessous, sinon palier sniper
  [dpi]                                                               # tout est optionnel
  stages = [{ dpi = 800, color = "#ff0000" }, { dpi = 1600, dpi_y = 3200 }]   # 1 à 5 paliers
  start_stage = 1                                                     # 1 = premier palier
  sniper = 400
  lift = 3                                                            # 1 (bas) à 5 (haut)
  angle_snap = false
  [rgb]                                                               # optionnel (D62)
  front = { effect = "static", color = "#ff6000" }                    # static ou off
  side = { effect = "off" }                                           # zone absente : éteinte (dpi : couleur du palier)
  ```
  Autres `type` : `default`, `disabled`, `mouse_button` (`button` = left right middle back forward wheel_up wheel_down wheel_left wheel_right), `dpi_up`, `dpi_down`, `dpi_cycle`, `loadout_next`, `loadout_prev` (ordre des identifiants), `loadout_set` (`id`).
- Limites : 256 pas, délai ≤ 60 s, `times` 1–1000, DPI 100–18000 par 50, 5 paliers, lift 1–5, 64 classes de fenêtre.
- Image de profil (optionnelle) : `loadouts/<id>.png`, carré de 128 px au plus (PNG, JPEG, BMP ou WebP choisi, recadré au centre et réduit par l'interface), suit la duplication et la suppression ; ignorée par le démon et par la sauvegarde complète. Sans image : silhouette de la souris aux couleurs du thème.
- Export/import : archive `.addr` (zip) d'un ou plusieurs Loadouts : `loadouts/<id>.toml` (format habituel, schema_version, sans chemin absolu) et `loadouts/<id>.png` si image. L'import valide tous les Loadouts avant d'écrire quoi que ce soit (un invalide = rien d'importé), confirme les commandes de tous d'un coup, renomme « Nom (2) » en cas de conflit et copie les images. Ancien export `.toml`/`.zip` non reconnu.
- Import étranger (`addr_core::foreign`, reconnu au contenu) : ckb-next `.ckb` (zip, un mode = un Loadout ; touches `thumbN` → `side_N`) et iCue `.cueprofile` (XML cereal, actions de la « SCIMITAR RGB ELITE », sinon d'une autre Scimitar ; `MouseGN` → `side_N`). Repris : touches (positions physiques), macros ckb-next (raccourci ou séquence), boutons de souris, DPI +/−/cycle/sniper, mode suivant/précédent. Ignoré et signalé : DPI, éclairage, programmes, autres actions.

## Extensibilité
De nouvelles options et pages arriveront. Toute nouvelle fonction ajoute : une variante d'enum ou un champ `Option`/`#[serde(default)]` (les vieux fichiers restent lisibles), et une page/section UI enregistrée dans le registre de pages.
