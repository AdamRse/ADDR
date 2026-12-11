# ADDR

Configurateur Linux léger pour la souris **Corsair Scimitar RGB Elite** : remappage des boutons, DPI, RGB, Loadouts (un par jeu) appliqués automatiquement selon la fenêtre active. Aucun module noyau, aucune ressource consommée au repos.

Matériel pris en charge : Corsair Scimitar RGB Elite (USB `1b1c:1b8b`). Bureau : tout Linux récent pour les boutons, DPI et RGB ; KDE Plasma (Wayland ou X11) pour le changement de Loadout selon la fenêtre active.

## Installation (paquet Debian/Ubuntu, recommandé)
Le paquet installe tout : les commandes `addr`, `addrd` et `addr-gui`, la règle udev (accès à la souris sans sudo), le service du démon (activé pour tous les utilisateurs) et l'entrée **ADDR** du menu des applications.

1. Construire le paquet (prérequis de compilation ci-dessous, sans sudo) :
   ```sh
   scripts/build-deb.sh          # → target/deb/addr_0.1.0_amd64.deb
   ```
2. L'installer :
   ```sh
   sudo apt install ./target/deb/addr_0.1.0_amd64.deb
   ```
   Le démon démarre aussitôt pour les sessions ouvertes, puis à chaque connexion. Mise à jour : reconstruire, puis `sudo apt install --reinstall ./target/deb/addr_0.1.0_amd64.deb` (`--reinstall` tant que le numéro de version ne change pas) ; le démon redémarre avec le nouveau binaire.
3. **ckb-next** pilote la même souris : arrêtez-le (l'installation le signale s'il tourne).
   ```sh
   sudo systemctl disable --now ckb-next-daemon
   ```

Le paquet est construit pour la distribution de la machine qui le compile (Ubuntu 26.10 et plus récentes) : sur une distribution plus ancienne, construisez-le sur celle-ci.

Le démon dort tant que rien ne se passe (0 % CPU, < 5 Mo de mémoire) et applique le Loadout actif dès que la souris est branchée.
```sh
systemctl --user status addrd      # état du service
journalctl --user -u addrd -f      # journal en direct
systemctl --user restart addrd     # redémarrage (stop / start / reload aussi)
systemctl --user mask --now addrd  # ne plus le lancer pour vous (annuler : unmask puis start)
```

## Installation depuis les sources (développement)
Pour tester le code sans construire de paquet, sans sudo au quotidien. Incompatible avec le paquet installé (retirez-le d'abord : `sudo apt remove addr`).
```sh
sudo scripts/install.sh        # une fois : règle udev /etc/udev/rules.d/70-addr.rules
scripts/install-user.sh        # à chaque mise à jour du code, SANS sudo
```
`install-user.sh` compile, copie `addr`, `addrd` et `addr-gui` dans `~/.local/bin`, ajoute **ADDR** au menu, installe le service `~/.config/systemd/user/addrd.service`, l'active et le (re)lance. Vérification des droits : `ls -l /dev/hidraw*` affiche un `+` (ACL) sur les nœuds de la souris.

## Prérequis (compilation)
1. **Rust stable** ≥ 1.95 via rustup (installation utilisateur, sans sudo) :
   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -c rustfmt -c clippy
   source "$HOME/.cargo/env"
   ```
2. **Paquets système** (Debian/Ubuntu/Kubuntu) :
   ```sh
   sudo apt install build-essential pkg-config libudev-dev libxkbcommon-dev libfontconfig-dev dpkg-dev
   ```
   - `libudev-dev` : détection de la souris (hidapi, hotplug).
   - `libxkbcommon-dev` : layouts clavier et GUI. Les données `xkb-data` et `libx11-data` (tables de composition des touches mortes), installées d'office sur un bureau, servent aussi aux tests.
   - `libfontconfig-dev` : polices de la GUI (Slint).
   - `dpkg-dev` : construction du paquet (`dpkg-shlibdeps`).

## Compilation et vérifications
```sh
cargo build --release            # binaires dans target/release/ : addr, addrd, addr-gui
cargo build --profile daemon -p addr-daemon   # addrd optimisé en taille (target/daemon/), celui qui est installé
cargo test --workspace           # tests unitaires
cargo test --workspace -- --ignored   # tests matériels (souris branchée)
cargo clippy --workspace --all-targets -- -D warnings
scripts/build-deb.sh [--no-build]     # paquet .deb (--no-build : binaires déjà compilés)
scripts/test-deb.sh              # installe, essaie puis purge le paquet dans un conteneur Docker vierge
```

## Utilisation
```sh
addr probe              # détecte la souris, affiche firmware, DPI, couleurs (lecture seule)
addr probe --no-hid     # infos système seulement (aucune communication avec la souris)
addr probe --events 60  # affiche les boutons pressés pendant 60 s (la souris reste utilisable)
```

### Loadouts (un par jeu)
Rangés dans `~/.config/addr/loadouts/` (un fichier `.toml` par Loadout, format décrit dans `.ai/specs.md`). Le Loadout « Défaut » existe toujours.
```sh
addr loadout list                          # liste (* = actif)
addr loadout new "Counter-Strike 2"        # crée (identifiant : counter-strike-2)
addr loadout new "CS2 bis" --from counter-strike-2   # duplique
addr loadout show [ID] [--toml]            # détail (Loadout actif par défaut)
addr loadout rename counter-strike-2 "CS2" # renomme (l'identifiant ne change pas)
addr loadout use counter-strike-2          # choisit le Loadout actif
addr loadout export counter-strike-2 cs2.toml   # exporte (sans fichier : affiche)
addr loadout import cs2.toml [--name N] [--replace]  # importe (renomme « Nom (2) » en cas de conflit)
addr loadout rm counter-strike-2           # supprime
```
Si le démon tourne, `addr loadout use` lui transmet le choix et il l'applique aussitôt ; les autres modifications lui sont signalées.

### Remap des boutons
Boutons : `side_1` à `side_12` (latéraux), `wheel_click`, `dpi_up` (bouton DPI avant), `dpi_down` (bouton DPI arrière). Les clics gauche et droit sont protégés ; la molette haut/bas ne se remappe pas. Sans `--loadout`, c'est le Loadout actif qui est modifié, et le démon applique le changement aussitôt.
```sh
addr bind side_1 key g --label "Grenade"   # une touche (« g » selon votre layout)
addr bind side_2 key ctrl+shift+a          # avec modificateurs ; KEY_Q = position physique
addr bind side_3 mouse back                # bouton souris (left right middle back forward wheel_up…)
addr bind side_4 text "gg ez" --delay 20   # tape un texte
addr bind side_5 seq tap:e:50 tap:r --mode while_held   # séquence (once, while_held, toggle, N)
addr bind dpi_down dpi shift 400           # DPI temporaire tant que le bouton est maintenu
addr bind dpi_up dpi cycle                 # dpi up | down | cycle | shift [DPI]
addr bind wheel_click loadout next         # loadout next | prev | ID
addr bind side_6 disabled                  # le bouton ne fait plus rien
addr unbind side_6                         # comportement d'origine
addr bind --help                           # toute la syntaxe
```
Fonctionnement : les boutons latéraux sont interceptés sans rien changer à la souris. Remapper DPI± ou le clic molette fait passer la souris en « mode logiciel » : ADDR gère alors aussi DPI± (y compris leur comportement d'origine s'ils ne sont pas remappés). Ce mode coûte environ 1 % d'un cœur quand la souris bouge (0 au repos), et la souris revient à la normale dès que le Loadout n'en a plus besoin, à l'arrêt du démon ou au débranchement. Les changements de DPI ne sont jamais enregistrés dans la souris.

### DPI et capteur
Chaque Loadout peut avoir ses paliers DPI (1 à 5, avec la couleur de l'indicateur), son palier de départ, son sniper, son lift et son angle snap. Ce qui n'est pas réglé garde la valeur de la souris. Sans `--loadout`, c'est le Loadout actif qui est modifié.
```sh
addr dpi                                   # réglages du Loadout + valeurs actuelles de la souris
addr dpi stages 800 1600:#00ff00 3200x1600 # paliers : DPI, DPI X×Y, :couleur de l'indicateur
addr dpi start 2                           # palier sélectionné quand le Loadout s'applique
addr dpi sniper 400                        # DPI de `dpi shift` sans valeur
addr dpi lift 2                            # hauteur de décollage, 1 (bas) à 5 (haut)
addr dpi snap on                           # correction d'angle (on/off)
addr dpi lift none                         # `none` : revient au réglage de la souris
addr dpi reset                             # supprime tous les réglages DPI du Loadout
```
Rien n'est enregistré dans la souris : le démon applique ces réglages à chaque branchement et changement de Loadout, et rend à la souris ses propres réglages pour un Loadout sans DPI ou quand il s'arrête.

### Éclairage (RGB)
La souris a 5 zones : `front` (avant), `wheel` (molette), `dpi` (indicateur DPI), `side` (côté), `logo`. Sans réglage, un Loadout garde l'éclairage de la souris (l'effet de son profil enregistré, animé ou non). Dès qu'une zone est réglée, ADDR prend la main : chaque zone est une **couleur fixe** ou **éteinte** (la souris ne sait pas animer des couleurs choisies) ; une zone non réglée est éteinte, sauf l'indicateur DPI qui garde la couleur du palier.
```sh
addr rgb                         # réglage du Loadout + couleurs affichées par la souris
addr rgb set all '#ff6000'       # toutes les zones sauf l'indicateur DPI
addr rgb set logo '#00c0ff'      # une zone : front, wheel, dpi, side, logo
addr rgb set side off            # zone éteinte
addr rgb unset dpi               # l'indicateur DPI reprend la couleur du palier
addr rgb reset                   # le Loadout reprend l'éclairage de la souris
```
Rien n'est enregistré dans la souris : le démon applique les couleurs à chaque branchement et changement de Loadout, et rend à la souris son éclairage quand il s'arrête. Limite : un Loadout qui remappe DPI± ou le clic molette fige l'effet animé de la souris ; donnez-lui ses propres couleurs.

### Polling rate
Réglage global (pas par Loadout) : le changer fait se reconnecter la souris (environ 1 s sans pointeur).
```sh
addr polling                     # réglage enregistré et fréquence actuelle de la souris
addr polling set 500             # 125, 250, 500 ou 1000 Hz
addr polling unset               # ne plus imposer de fréquence
```

### Interface graphique
Lancez **ADDR** depuis le menu des applications (ou `addr-gui`). Elle n'existe que le temps de la fenêtre : la fermer quitte le programme, le démon fait le reste. La barre du haut montre en direct la souris, le démon, la fenêtre active, et permet de changer de Loadout actif. Si le démon est arrêté, un bandeau propose de le démarrer.
- **Loadouts** : créer, dupliquer, renommer, supprimer, rendre actif ; règles de fenêtre (texte exact ou « contient », casse) avec **Capturer la prochaine fenêtre** (cliquez ensuite sur le jeu) ; **Importer…** / **Exporter…** par la fenêtre de fichiers de Plasma.
- **Boutons** : schéma de la souris (dessus + 12 boutons latéraux). Cliquez un bouton pour l'éditer : label, type d'action, touche (cliquez le champ puis appuyez sur la touche, ou choisissez-la au **clavier visuel**, dessiné selon votre layout), séquences (pas, délais, mode, « texte à taper »). Rien n'est écrit avant **Enregistrer**. Touches mortes (`^`) et pavé numérique : passez par le clavier visuel.
- **RGB** : aperçu de la souris et une ligne par zone (couleur fixe, éteinte, ou couleur du palier pour l'indicateur DPI), code `#rrggbb` et palette. **Éclairage de la souris** / **Couleurs fixes** basculent entre les deux modes. Chaque changement est enregistré aussitôt : la souris change de couleur en direct si le Loadout est actif.
- Toute modification faite ailleurs (CLI, éditeur de texte) apparaît aussitôt.

Langue et thème, dans `~/.config/addr/config.toml` (relancer l'interface pour les appliquer) :
```toml
language = "en"          # fr ou en ; absent = langue du système (français par défaut)

[theme]
base = "light"           # dark (défaut) ou light
accent = "#e05a2f"       # remplace une valeur du thème
radius = 10
```
Valeurs modifiables : couleurs `bg`, `surface`, `surface_alt`, `border`, `text`, `text_muted`, `accent`, `accent_text`, `success`, `warning`, `danger` (`"#rrggbb"`) ; tailles `radius` (0–32), `spacing` (2–32), `font_size` (8–32). Une valeur invalide est ignorée et signalée (`addr-gui` lancé dans un terminal), les autres s'appliquent.

### Loadout selon la fenêtre active (KDE Plasma)
Un Loadout s'applique tout seul quand la fenêtre d'un jeu prend le focus. Quand vous la quittez, le Loadout choisi à la main (`addr loadout use`, souvent « Défaut ») revient. Rien à installer : le démon charge un petit script dans KWin à son démarrage et le retire à son arrêt. Il ne réagit qu'aux changements de focus, sans polling.

Une règle compare un texte à la **classe** de la fenêtre (Proton : `steam_app_730`, natif : `cs2`), en nom exact par défaut ou en « contient » avec `--contains`. Les majuscules sont ignorées, sauf avec `--case-sensitive`. Si deux Loadouts reconnaissent la même fenêtre, une règle exacte l'emporte sur une règle « contient ».
```sh
addr window                       # fenêtre active (classe) et Loadout correspondant
addr window current --next        # attend la prochaine fenêtre : lancer puis cliquer sur le jeu
addr window add --next --loadout counter-strike-2   # ajoute la classe du jeu sur lequel on clique
addr window add cs2 --loadout counter-strike-2      # règle exacte (Loadout actif sans --loadout)
addr window add steam_app_ --contains --loadout jeux   # tous les jeux Steam/Proton
addr window list                  # règles de tous les Loadouts
addr window rm cs2 --loadout counter-strike-2
addr window watch                 # affiche chaque changement de fenêtre (Ctrl+C)
```
Changer de Loadout (bouton `loadout next`…) pendant un jeu reconnu ne dure que jusqu'au prochain changement de fenêtre.

### Démon
```sh
addr daemon status               # Loadout actif, souris, fenêtre active, mémoire, threads, temps CPU
addr daemon status --sample 30   # mesure en plus l'usage CPU pendant 30 s
addr daemon reload               # relit les fichiers et réapplique le Loadout actif
```

### Layout clavier
Les touches sont enregistrées par position physique (`KEY_Q`) et affichées selon votre layout : `KEY_Q` s'affiche « A » en AZERTY. Le layout est détecté automatiquement (KDE, puis réglages système).
```sh
addr layout                      # layout utilisé et sa source
addr layout set de               # fixe le layout à la main (prioritaire)
addr layout set --auto           # revient à la détection automatique
addr layout keys [--layout us]   # toutes les touches et leur libellé
addr layout label KEY_Q KEY_W    # libellé de quelques touches
addr layout type "Été ê"         # touches à frapper pour écrire un texte
addr layout watch [--timeout 30] # affiche chaque changement de layout dans KDE
```

## Tests manuels
_Procédures à suivre par l'utilisateur, ajoutées à chaque étape._

### Étape 0 — Fondations
1. `cargo build --release` se termine sans erreur.
2. `./target/release/addr` affiche `addr 0.1.0`.

### Étape 1 — Protocole et détection
1. `sudo systemctl stop ckb-next-daemon` puis `sudo scripts/install.sh` (une fois).
2. `cargo build --release && ./target/release/addr probe` : affiche la souris, ses interfaces, « Firmware : 3.20 », le polling, les paliers DPI et les couleurs, **sans sudo**.
3. `./target/release/addr probe --events 30` : appuyer sur les boutons. Les latéraux affichent `KEY_1` à `KEY_EQUAL`, les clics `BTN_*`, la molette `REL_WHEEL`. Les boutons DPI n'affichent rien (c'est normal). Le pointeur reste utilisable.
4. `cargo test --workspace -- --ignored` (souris branchée) : 2 tests matériels OK.

### Étape 2 — Modèle Loadout
Sans souris. Pour ne pas toucher à votre configuration, travaillez dans un dossier de test :
```sh
cargo build --release && export XDG_CONFIG_HOME=/tmp/addr-test && A=./target/release/addr
```
1. `$A loadout list` : affiche `* default  Défaut`.
2. `$A loadout new "Counter-Strike 2"` puis `$A loadout use counter-strike-2` : `list` met l'étoile sur `counter-strike-2`.
3. Ajouter à la fin de `/tmp/addr-test/addr/loadouts/counter-strike-2.toml` :
   ```toml
   [bindings.side_1]
   label = "Grenade"
   action = { type = "key", key = "KEY_G", modifiers = ["ctrl"] }
   ```
   `$A loadout show` affiche `side_1  Grenade  touche Ctrl+KEY_G  [KEY_G=G]`.
4. `$A loadout export counter-strike-2 /tmp/cs2.toml` puis `$A loadout import /tmp/cs2.toml` : importé sous « Counter-Strike 2 (2) ».
5. Remplacer `side_1` par `left` dans `/tmp/cs2.toml` : `$A loadout import /tmp/cs2.toml` est refusé (clic gauche protégé) et rien n'est créé.
6. `$A loadout rm default` est refusé ; `$A loadout rm counter-strike-2` fonctionne et « Défaut » redevient actif.
7. Nettoyage : `rm -r /tmp/addr-test /tmp/cs2.toml && unset XDG_CONFIG_HOME`.

### Étape 3 — Layouts clavier
Sans souris. Même dossier de test que l'étape 2 :
```sh
cargo build --release && export XDG_CONFIG_HOME=/tmp/addr-test && A=./target/release/addr
```
1. `$A layout` : affiche votre layout (`fr — source : KDE Plasma`) et `KEY_Q → A, KEY_W → Z`.
2. `$A layout label KEY_Q KEY_Y --layout de` : `Q` et `Z` (QWERTZ).
3. `$A layout type "Été ê @"` : `ê` = `KEY_LEFTBRACE [^] puis KEY_E`, `@` = `AltGr+KEY_0`. `$A layout type "ç" --layout us` échoue avec un message clair.
4. Suivi à chaud : si vous avez au moins deux layouts dans KDE (Configuration du système → Clavier → Dispositions), lancez `$A layout watch` puis changez de layout (raccourci ou applet) : chaque changement s'affiche. Ctrl+C pour quitter.
5. `$A layout set de` puis `$A layout` : source « réglage manuel ». `$A layout set zz` est refusé. `$A layout set --auto` revient à KDE.
6. `cargo test --workspace -- --ignored detects_session --nocapture` : affiche le layout détecté.
7. Nettoyage : `rm -r /tmp/addr-test && unset XDG_CONFIG_HOME`.

### Étape 4 — Démon `addrd`
Souris branchée, ckb-next arrêté, règle udev installée (étape 1).
1. `scripts/install-user.sh` (sans sudo) se termine par « Démon actif ». `systemctl --user status addrd` affiche `active (running)` et `Tasks: 1`.
2. `journalctl --user -u addrd -n 10` montre « souris branchée », « souris prête (…, firmware 3.20) » et « Loadout « Défaut » … appliqué ».
3. `addr daemon status --sample 30` (sans toucher la souris) : `Mémoire (RSS)` < 5 Mo, `Threads : 1`, `CPU au repos : 0.00 %`.
4. Branchement à chaud : lancez `journalctl --user -u addrd -f`, débranchez la souris (« souris débranchée », « souris libérée »), attendez 3 s, rebranchez-la (« souris branchée », puis le Loadout appliqué). Un seul message par branchement. Ctrl+C pour quitter.
5. `addr loadout new "Test"` puis `addr loadout use test` : le journal affiche aussitôt « Loadout « Test » (test) appliqué ». `addr loadout use nope` est refusé. `addr loadout use default && addr loadout rm test`.
6. Une seule instance : `addrd` lancé à la main répond « un autre addrd tourne déjà » et s'arrête.
7. `systemctl --user stop addrd` : le journal affiche « souris libérée » puis « arrêt ». `addr daemon status` répond « addrd ne tourne pas ». `systemctl --user start addrd` pour le relancer.
8. Redémarrage de session (facultatif) : après reconnexion, `systemctl --user status addrd` est `active` sans action de votre part.

### Étape 5 — Remap des boutons
Souris branchée, ckb-next arrêté, `scripts/install-user.sh` relancé. Ouvrez un document vide dans Kate pour voir les frappes.
1. Loadout de test :
   ```sh
   addr loadout new "Test" && addr loadout use test
   addr bind side_1 key a && addr bind side_2 text "Été ê" && addr bind side_3 seq tap:z:150 --mode while_held
   addr bind side_4 dpi shift 400 && addr bind side_5 mouse back && addr bind side_6 disabled
   ```
   `journalctl --user -u addrd -n 5` affiche « boutons latéraux capturés » puis « 6 bouton(s) remappé(s) ».
2. Latéral 1 tape « a » (aussi en AZERTY) ; 2 tape « Été ê » ; 3 maintenu tape « z » en boucle et s'arrête au relâchement ; 4 maintenu ralentit le pointeur (400 DPI) jusqu'au relâchement ; 5 = page précédente dans un navigateur ; 6 ne fait rien ; 7 à 12 gardent leur comportement d'origine (« è_çà)= » en AZERTY). Clics et molette normaux, aucune latence perceptible.
3. Mode logiciel : `addr bind wheel_click text "molette" && addr bind dpi_down dpi shift` ; le journal affiche « mode logiciel activé ». Clic molette tape « molette » ; DPI arrière maintenu = sniper ; DPI avant (sans binding) ramène au premier palier comme d'origine ; les latéraux du point 2 fonctionnent toujours.
4. `addr loadout use default` : le journal affiche « mode matériel rétabli » et « boutons latéraux relâchés » ; tous les boutons retrouvent leur comportement d'origine, le palier DPI est conservé.
5. `addr loadout use test`, puis `systemctl --user stop addrd` : souris redevenue normale. `systemctl --user start addrd`.
6. Débranchez la souris en mode logiciel, rebranchez-la : le Loadout est réappliqué, le journal ne montre aucune erreur.
7. `addr bind wheel_up mouse back` est refusé ; `addr bind left disabled` est refusé.
8. `addr daemon status --sample 30` sans toucher la souris : RSS < 5 Mo, 1 thread, 0.00 %.
9. `cargo test --workspace -- --ignored` (souris branchée, démon arrêté) : tests matériels OK (dont 2 qui écrivent puis restaurent le DPI actif).
10. Nettoyage : `addr loadout use default && addr loadout rm test`.

### Étape 6 — DPI et polling rate
Souris branchée, ckb-next arrêté, `scripts/install-user.sh` relancé.
1. `addr dpi` : affiche « DPI : réglages de la souris » puis les paliers actuels de la souris (le courant est marqué).
2. Loadout de test :
   ```sh
   addr loadout new "Test" && addr loadout use test
   addr dpi stages 400:#ff0000 1600:#00ff00 3200:#0000ff && addr dpi start 2
   ```
   L'indicateur DPI passe au vert, le pointeur est à 1600 DPI. `addr dpi` montre les paliers 4 et 5 « désactivé ».
3. Bouton DPI arrière (sans binding) : palier suivant en boucle (vert → bleu → rouge → vert…), sans jamais passer par les paliers 4 et 5 ; DPI avant ramène au premier palier (rouge).
4. `addr dpi lift 1 && addr dpi snap on` : `addr dpi` affiche « lift 1 · angle snap oui ». Soulevez légèrement la souris : le pointeur s'arrête dès qu'elle quitte le tapis ; un trait à main levée dans un logiciel de dessin est plus droit.
5. Sniper du Loadout : `addr dpi sniper 200 && addr bind side_1 dpi shift`. Latéral 1 maintenu = pointeur très lent ; relâché = retour au palier d'avant.
6. `addr loadout use default` : l'indicateur et les DPI redeviennent ceux d'origine (`addr dpi` affiche les valeurs du point 1). `addr loadout use test` : réglages du Loadout de retour.
7. Avec le Loadout « Test » actif, `systemctl --user stop addrd` : la souris reprend ses réglages d'origine. `systemctl --user start addrd` : ceux du Loadout reviennent. Débranchez/rebranchez : idem.
8. Polling : `addr polling set 500` (pointeur figé ~1 s), puis `addr polling` affiche « Souris : 500 Hz ». Débranchez/rebranchez la souris : toujours 500 Hz (la souris l'enregistre : il tient aussi après un redémarrage du PC). `addr polling set 1000` pour revenir.
9. `addr dpi stages 125` et `addr dpi lift 9` sont refusés avec un message clair.
10. `addr daemon status --sample 30` sans toucher la souris : RSS < 5 Mo, 1 thread, 0.00 %.
11. `cargo test --workspace -- --ignored` (souris branchée) : 5 tests matériels OK (ils écrivent puis restaurent des valeurs actives).
12. Nettoyage : `addr loadout use default && addr loadout rm test`.

### Étape 7 — Détection de fenêtre
KDE Plasma, souris branchée, `scripts/install-user.sh` relancé.
1. `journalctl --user -u addrd -n 10` affiche « détection de fenêtre : kwin ». `addr daemon status` affiche « Fenêtres : kwin, fenêtre active … ».
2. `addr window` affiche la classe de votre terminal (ex. `org.kde.konsole`) et « Règle : aucune ».
3. Loadout de test lié à Kate :
   ```sh
   addr loadout new "Test" && addr bind side_1 key a --loadout test
   addr window add --next --loadout test      # puis cliquez sur une fenêtre Kate
   ```
   La règle ajoutée est `org.kde.kate`.
4. `journalctl --user -u addrd -f` dans le terminal, puis cliquez sur Kate : « Loadout test (fenêtre org.kde.kate) », et le latéral 1 tape « a ». Revenez au terminal : « Défaut » est réappliqué, le latéral 1 tape de nouveau « 1 » (ou « & » en AZERTY). Faites plusieurs allers-retours : un seul message à chaque fois, sans délai perceptible.
5. `addr window watch`, puis passez d'une fenêtre à l'autre (Alt+Tab, bureau vide, menu des applications) : chaque fenêtre s'affiche avec son Loadout. Le bureau vide affiche `(bureau)` ; ouvrir le menu ou cliquer sur le panneau ne change rien. Ctrl+C.
6. Choix temporaire : `addr bind side_2 loadout next --loadout test`. Dans Kate, le latéral 2 passe au Loadout suivant. Revenez au terminal puis à Kate : le Loadout « Test » revient. `addr loadout list` garde l'étoile sur « Défaut ».
7. Règle « contient » : `addr window rm org.kde.kate --loadout test && addr window add KATE --contains --loadout test` : Kate active toujours « Test ». Avec `--case-sensitive` en plus (`rm` puis `add`), elle ne le fait plus.
8. `systemctl --user stop addrd` : `qdbus6 org.kde.KWin /Scripting org.kde.kwin.Scripting.isScriptLoaded addr-window` répond `false`. `systemctl --user start addrd` : `true`.
9. `addr daemon status --sample 30` sans toucher à rien : RSS < 5 Mo, 1 thread, 0.00 %.
10. Nettoyage : `addr loadout rm test`.

### Étape 8 — Socle de l'interface graphique
KDE Plasma, souris branchée, `scripts/install-user.sh` relancé.
1. Ouvrez le menu des applications et cherchez « ADDR » : l'entrée a son icône (souris bleue). Lancez-la : la fenêtre s'ouvre presque instantanément, et la barre des tâches affiche la même icône.
2. Barre du haut : « Souris branchée », « Démon actif », « Fenêtre : io.github.adamrse.Addr » (la fenêtre d'ADDR elle-même), « Loadout actif : Défaut ». En bas à gauche : « Démon 0.1.0 ».
3. Cliquez sur Loadouts, Boutons et RGB dans la barre latérale : chaque page s'affiche et l'entrée choisie est surlignée.
4. Changement de Loadout dans les deux sens :
   ```sh
   addr loadout new "Test"
   addr loadout use test       # la liste du haut affiche « Test » tout de suite
   ```
   Puis choisissez « Défaut » dans la liste du haut : `addr loadout list` met l'étoile sur « Défaut ».
5. Cliquez sur un terminal, puis revenez sur ADDR : la classe de fenêtre change (ex. `org.kde.konsole`).
6. `systemctl --user stop addrd` : un bandeau orange « Le démon addrd est arrêté… » apparaît, la souris passe à « état inconnu ». Changez de Loadout dans la liste : ça marche (fichiers modifiés directement, `addr loadout list` le confirme). Cliquez sur **Démarrer le démon** : le bouton affiche « Démarrage… », puis le bandeau disparaît et « Démon actif » revient.
7. Anglais et thème clair : ajoutez à `~/.config/addr/config.toml` les lignes `language = "en"`, puis `[theme]` et `base = "light"`, et relancez ADDR : textes en anglais, thème clair. Ajoutez `accent = "#e05a2f"` : l'accent devient orange. Ajoutez `oops = 1` puis lancez `addr-gui` dans un terminal : un avertissement « [theme] oops ignoré : clé inconnue » s'affiche, et le reste s'applique. Retirez ces lignes ensuite.
8. Au repos, fenêtre ouverte : `top -p $(pidof addr-gui)` affiche 0 % CPU ; `RUST_LOG=addr_gui=debug addr-gui` affiche « fenêtre prête en … ms » (moins de 300).
9. Fermez la fenêtre : `pidof addr-gui` ne renvoie plus rien, et le démon tourne toujours.
10. Nettoyage : `addr loadout use default && addr loadout rm test`.

### Étape 9 — Pages Loadouts et Boutons
KDE Plasma, souris branchée, démon actif, `scripts/install-user.sh` relancé. Ces tests modifient vos Loadouts : sauvegardez d'abord `cp -r ~/.config/addr ~/addr-sauvegarde`.
1. **Loadouts** → **Nouveau**, nom « Test GUI », **Valider** : il apparaît dans la liste et s'ouvre. `addr loadout list` le montre.
2. **Renommer** en « Test 2 », **Dupliquer** (« Test 2 (copie) » proposé), puis supprimez la copie (**Supprimer** → confirmer). « Défaut » : le bouton **Supprimer** est grisé.
3. Dans un terminal : `addr loadout rename test-gui "Renommé CLI"` : le nom change aussitôt dans la fenêtre, sans la relancer.
4. Règles : tapez `konsole`, **Ajouter** ; cochez **Contient** ; modifiez le texte et validez par Entrée ; supprimez la règle (corbeille). Puis **Capturer la prochaine fenêtre**, cliquez sur un terminal : bandeau vert « Règle ajoutée pour la fenêtre « org.kde.konsole » », la règle est dans la liste. Revenez sur ADDR, cliquez sur le terminal : la barre du haut affiche ce Loadout actif ; revenez : le Loadout de base revient. Supprimez la règle.
5. **Exporter…** : la fenêtre de fichiers de Plasma s'ouvre avec `test-gui.toml` proposé ; enregistrez dans `~/Documents`. **Importer…** ce fichier : bandeau « importé sous le nom « … (2) » ». Supprimez l'import.
6. **Boutons**, Loadout modifié « Renommé CLI » : le schéma s'affiche ; clics gauche/droit et crans de molette sont grisés (survol : « non remappable »). **Vérifiez l'orientation du panneau latéral** : le bouton 1 du schéma (en haut à gauche, côté « avant ») doit correspondre au bouton physique qui donne `KEY_1` avec un Loadout sans binding actif (`addr probe --events 30`). Sinon, signalez la vraie disposition.
7. Cliquez **Latéral 1** → Action « Touche clavier » → cliquez le champ → appuyez sur `A` (clavier AZERTY) : il affiche « A » ; **Clavier visuel** : la touche « A » est surlignée (position `KEY_Q`). Cochez Ctrl, Label « Test », **Enregistrer**. Le schéma affiche « Test » ; `addr loadout show test-gui` (l'identifiant ne change pas au renommage) montre `KEY_Q` avec `ctrl`. Rendez ce Loadout actif et appuyez sur le latéral 1 dans un éditeur de texte : Ctrl+A (tout sélectionner).
8. Capture des modificateurs : sur **Latéral 2**, cliquez le champ, appuyez seulement sur Maj puis relâchez : « Maj gauche ». Puis Ctrl+Shift+E : « E » avec Ctrl et Shift cochés.
9. Séquence : **Latéral 3** → « Séquence (macro) », mode « Une fois par appui », texte `gg` délai 20 → **Ajouter le texte** : deux pas « Taper G ». **Ajouter un pas**, choisissez « clic gauche » comme entrée ; montez-le avec ↑ ; **Enregistrer**. Testez dans un éditeur. Puis ajoutez un pas « Appuyer » sans « Relâcher » et enregistrez : message « Binding refusé : … reste enfoncée à la fin ».
10. **DPI arrière** → « DPI : sniper », cochez **DPI précis**, `400`, **Enregistrer** : maintenir le bouton ralentit le pointeur.
11. **Fermez** l'éditeur sans enregistrer après une modification : rien n'est écrit (`addr loadout show`).
12. Changez de layout clavier dans Plasma (si vous en avez plusieurs) : le clavier visuel et les libellés suivent.
13. Au repos, fenêtre ouverte : `top -p $(pidof addr-gui)` affiche 0 % CPU.
14. Nettoyage : `addr loadout use default`, supprimez « Renommé CLI » dans la page Loadouts, puis comparez avec la sauvegarde.

### Étape 10 — RGB
Souris branchée, `scripts/install-user.sh` relancé (le démon doit être la nouvelle version : `systemctl --user status addrd` le montre redémarré). Regardez la souris pendant ces tests.
1. `addr loadout new "Test RGB" && addr loadout use test-rgb` : l'éclairage ne change pas (Loadout sans couleurs).
2. Identification des zones :
   ```sh
   addr rgb set front '#ff0000' && addr rgb set wheel '#00ff00' && addr rgb set side '#0000ff' && addr rgb set logo '#ffffff'
   ```
   Attendu : bande avant **rouge**, molette **verte**, bloc latéral **bleu**, logo **blanc**, et l'animation s'arrête. **Signalez toute zone inversée.** `addr rgb` affiche ces quatre couleurs comme « couleurs affichées ».
3. Indicateur DPI non réglé : changez de palier avec les boutons DPI. **L'indicateur suit-il la couleur du palier ?** (hypothèse à confirmer)
4. `addr rgb set dpi '#ff00ff'` : l'indicateur devient magenta, même en changeant de palier ? Puis `addr rgb unset dpi` : il reprend la couleur du palier.
5. `addr rgb set side off` : le bloc latéral s'éteint. `addr rgb set all '#ff6000'` : tout passe à l'orange sauf l'indicateur DPI.
6. `addr loadout use default` : l'éclairage animé de la souris revient. `addr loadout use test-rgb` : l'orange revient.
7. `systemctl --user stop addrd` : l'éclairage animé revient. `systemctl --user start addrd` : l'orange revient.
8. Interface : ouvrez **RGB**, Loadout modifié « Test RGB ». Cliquez une zone (aperçu ou ligne), puis une couleur de la palette : la souris change aussitôt. Tapez `#00ffff` dans le champ du logo : il change dès le dernier caractère ; `#00ff` puis Entrée : le champ s'encadre de rouge et rien ne change. **Éclairage de la souris** : l'animation revient et les lignes disparaissent ; **Couleurs fixes** : tout passe au blanc.
9. Au repos : `top -p $(pidof addrd)` affiche 0 % CPU avec des couleurs fixes.
10. Nettoyage : `addr loadout use default && addr loadout rm test-rgb`.

### Étape 11 — Paquet
Souris branchée, KDE Plasma. Ces tests remplacent l'installation de développement par le paquet (vos Loadouts sont conservés).
1. Retirez l'installation de développement : `scripts/uninstall-user.sh` puis `sudo scripts/uninstall.sh`. `which addr` ne renvoie plus rien.
2. `scripts/build-deb.sh` : se termine par « Paquet : …/target/deb/addr_0.1.0_amd64.deb ». `scripts/test-deb.sh` (Docker) : toutes les lignes `ok`, puis « Paquet vérifié ».
3. `sudo apt install ./target/deb/addr_0.1.0_amd64.deb` : aucune erreur (avertissement ckb-next seulement s'il tourne). Sans vous reconnecter, `systemctl --user status addrd` affiche `active (running)`, `/usr/lib/systemd/user/addrd.service; enabled` et `/usr/bin/addrd`. Votre Loadout de base est appliqué à la souris.
4. `which addr` affiche `/usr/bin/addr` ; `ls -l /dev/hidraw*` montre un `+` sur les nœuds de la souris ; `addr probe` fonctionne sans sudo.
5. Menu des applications : **ADDR** avec son icône lance l'interface (« Démon actif », « Souris branchée »). Facultatif : Discover affiche la fiche d'ADDR (description, licence).
6. Mise à jour : `sudo apt install --reinstall ./target/deb/addr_0.1.0_amd64.deb` ; `systemctl --user status addrd` montre un démarrage de quelques secondes (démon relancé).
7. `systemctl --user mask --now addrd` : démon arrêté, la souris retrouve ses réglages. `systemctl --user unmask addrd && systemctl --user start addrd` : il revient.
8. Redémarrez la session : le démon est actif sans action de votre part.
9. `sudo apt remove addr` : la souris retrouve son éclairage et ses réglages, `which addr` ne renvoie rien, ADDR disparaît du menu, `~/.config/addr` est intact. Puis réinstallez le paquet (point 3) pour l'usage quotidien, ou revenez à l'installation de développement (`sudo scripts/install.sh` puis `scripts/install-user.sh`).
10. Paquet installé, `scripts/install-user.sh` refuse de s'installer et explique pourquoi.

## Désinstallation
Paquet :
```sh
sudo apt remove addr           # arrête le démon (la souris retrouve ses réglages), retire tout
```
Installation depuis les sources :
```sh
scripts/uninstall-user.sh      # démon, commandes, interface graphique et entrée du menu
sudo scripts/uninstall.sh      # règle udev
```
Vos Loadouts et réglages (`~/.config/addr`) sont toujours conservés : supprimez ce dossier à la main pour les effacer.

## Licence
GPL-3.0-or-later (voir `LICENSE`).
