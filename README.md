# ADDR

Configurateur Linux léger pour la souris **Corsair Scimitar RGB Elite** : remappage des boutons, DPI, RGB, Loadouts (un par jeu) appliqués automatiquement selon la fenêtre active. Aucun module noyau, aucune ressource consommée au repos.

Matériel pris en charge : Corsair Scimitar RGB Elite, les deux révisions (USB `1b1c:1b8b` et `1b1c:1be3`). Sur la `1be3`, le clic molette n'est pas remappable et le lift-off n'est pas réglable ; une seule souris est pilotée à la fois (la `1b8b` si les deux sont branchées). Bureau : tout Linux récent pour les boutons, DPI et RGB ; KDE Plasma (Wayland ou X11) pour le changement de Loadout selon la fenêtre active.

## Installation (paquet Debian/Ubuntu, recommandé)
Le paquet installe tout : les commandes `addr`, `addrd` et `addr-gui`, la règle udev (accès à la souris sans sudo), le service du démon (activé pour tous les utilisateurs) et l'entrée **ADDR** du menu des applications.

1. Télécharger le `.deb` de la dernière version sur la page [Releases](https://github.com/AdamRse/ADDR/releases) (Ubuntu 22.04+, Debian 12+). Ou le construire (prérequis de compilation ci-dessous, sans sudo ; le paquet ne fonctionne alors que sur une distribution au moins aussi récente que la vôtre) :
   ```sh
   scripts/build-deb.sh          # → target/deb/addr_0.1.0_amd64.deb
   ```
2. L'installer, sans aucune question :
   ```sh
   sudo dpkg -i target/deb/addr_0.1.0_amd64.deb
   ```
   Le démon démarre aussitôt pour les sessions ouvertes, puis à chaque connexion, et **ADDR** apparaît dans le menu. **ckb-next**, qui pilote la même souris, est arrêté et désactivé automatiquement (il est rétabli à la désinstallation). Mise à jour : relancer la même commande avec le nouveau paquet ; le démon redémarre avec le nouveau binaire et une interface ouverte demande à être relancée. Un paquet plus ancien que la version installée est refusé (les deux versions sont affichées, rien n'est modifié) ; la même version est réinstallée après confirmation.

   **Mises à jour automatiques** : à chaque ouverture, l'interface cherche une nouvelle version sur GitHub. Si elle en trouve une, un bandeau propose **Installer** : le paquet est téléchargé, son empreinte est vérifiée, puis il est installé après saisie de votre mot de passe. **Relancer** ouvre ensuite la nouvelle version. Pour couper cette vérification : décochez-la dans les **Réglages** (engrenage en bas à gauche), ou `check_updates = false` dans `~/.config/addr/config.toml`.

Les bibliothèques requises sont présentes sur tout bureau Ubuntu ; si `dpkg` signale malgré tout une dépendance manquante, `sudo apt -f install` la complète.

Le paquet est construit pour la distribution de la machine qui le compile (Ubuntu 26.10 et plus récentes) : sur une distribution plus ancienne, construisez-le sur celle-ci.

Le démon dort tant que rien ne se passe (0 % CPU, < 5 Mo de mémoire) et applique le Loadout actif dès que la souris est branchée.
```sh
systemctl --user status addrd      # état du service
journalctl --user -u addrd -f      # journal en direct
systemctl --user restart addrd     # redémarrage (stop / start / reload aussi)
systemctl --user mask addr-autostart.target  # ne plus le lancer à l'ouverture de session (aussi dans les Réglages)
```

## Installation depuis les sources (développement)
Pour tester le code sans construire de paquet, sans sudo au quotidien. Incompatible avec le paquet installé (retirez-le d'abord : `sudo dpkg -r addr`).
```sh
sudo scripts/install.sh        # une fois : règle udev /etc/udev/rules.d/70-addr.rules
scripts/install-user.sh        # à chaque mise à jour du code, SANS sudo
```
`install-user.sh` compile, copie `addr`, `addrd` et `addr-gui` dans `~/.local/bin`, ajoute **ADDR** au menu, installe le service et sa cible de démarrage dans `~/.local/share/systemd/user/`, l'active et le (re)lance. Vérification des droits : `ls -l /dev/hidraw*` affiche un `+` (ACL) sur les nœuds de la souris.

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
scripts/check.sh                 # formatage, clippy et tests unitaires (résumé court)
cargo build --release            # binaires dans target/release/ : addr, addrd, addr-gui
cargo build --profile daemon -p addr-daemon   # addrd optimisé en taille (target/daemon/), celui qui est installé
cargo test --workspace           # tests unitaires
cargo test --workspace -- --ignored   # tests matériels (souris branchée)
cargo clippy --workspace --all-targets -- -D warnings
scripts/build-deb.sh [--no-build]     # paquet .deb (--no-build : binaires déjà compilés)
scripts/test-deb.sh              # installe, essaie puis purge le paquet dans un conteneur Docker vierge
```

**Publier une version** : `scripts/release.sh` part de `master` à jour, affiche la version actuelle et demande la nouvelle (supérieure, `X.Y` ou `X.Y.Z` ; `X.Y` devient `X.Y.0`). Il crée la branche `release/v<version>`, y écrit la version dans `Cargo.toml`, vérifie le code et construit un `.deb` local d'essai, puis, après confirmation, commite et pousse la branche. Il reste à ouvrir et merger la PR sur `master` : le workflow GitHub `release` compile alors le `.deb` sur Ubuntu 22.04, le teste et publie la release `v<version>` (`.deb` + `SHA256SUMS`). Les interfaces installées la proposent à leur prochaine ouverture. Un push sans changement de version ne publie rien. (`edition = "2024"` dans `Cargo.toml` est l'édition du langage Rust, pas une date.)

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
addr loadout export jeux.addr cs2 dota-2   # exporte ces Loadouts et leurs images (sans ID : tous)
addr loadout import jeux.addr [--name N] [--replace]  # importe (renomme « Nom (2) » en cas de conflit)
addr loadout import profil.ckb                       # aussi les exports ckb-next (.ckb) et iCue (.cueprofile)
addr loadout import obs.addr --allow-commands        # requis si un Loadout lance des commandes (vérifiez-les)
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
addr bind side_7 exec -- obs --startreplaybuffer   # lance un programme (sans shell ; « ~/ » accepté)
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
La souris a 5 zones : `front` (avant), `wheel` (molette), `dpi` (indicateur DPI), `side` (côté), `logo`. Chaque zone est une **couleur fixe** ou **éteinte** (pas d'effet animé). Un Loadout sans couleurs affiche celles enregistrées dans la souris (blanc sur la révision 1be3, qui ne permet pas de les lire) ; dès qu'une zone est réglée, une zone non réglée est éteinte, sauf l'indicateur DPI qui garde la couleur du palier.
```sh
addr rgb                         # réglage du Loadout + couleurs affichées par la souris
addr rgb set all '#ff6000'       # toutes les zones sauf l'indicateur DPI
addr rgb set logo '#00c0ff'      # une zone : front, wheel, dpi, side, logo
addr rgb set side off            # zone éteinte
addr rgb brightness all 40       # intensité (0 à 100 %) des zones en couleur fixe
addr rgb unset dpi               # l'indicateur DPI reprend la couleur du palier
addr rgb import                  # recopie dans le Loadout les couleurs enregistrées dans la souris
addr rgb save                    # enregistre les couleurs du Loadout dans la souris
```
Le démon applique les couleurs à chaque branchement et changement de Loadout. Seul `save` (ou « Enregistrer dans la souris » dans l'interface) écrit dans la mémoire de la souris (révision 1b8b seulement), sans l'indicateur DPI. Limite : démon arrêté, une zone animée par le profil de la souris (iCUE) garde son animation.

### Polling rate
Réglage global (pas par Loadout) : le changer fait se reconnecter la souris (environ 1 s sans pointeur).
```sh
addr polling                     # réglage enregistré et fréquence actuelle de la souris
addr polling set 500             # 125, 250, 500 ou 1000 Hz
addr polling unset               # ne plus imposer de fréquence
```

### Interface graphique
Lancez **ADDR** depuis le menu des applications (ou `addr-gui`). Elle n'existe que le temps de la fenêtre : la fermer quitte le programme, le démon fait le reste. La barre du haut montre en direct la souris, le démon, la fenêtre active, et permet de changer de Loadout actif. Si le démon est arrêté, un bandeau propose de le démarrer.
- **Loadouts** : créer, dupliquer, renommer, supprimer, rendre actif ; mettre en favori (en tête des listes) ; **Image…** de profil (PNG, JPEG, BMP ou WebP, recadrée et réduite) ; règles de fenêtre (texte exact ou « contient », casse) avec **Capturer la prochaine fenêtre** (cliquez ensuite sur le jeu) ; **Exporter…** (cases à cocher : un, plusieurs ou tous les Loadouts, images comprises, dans une archive `.addr`) / **Importer…** par la fenêtre de fichiers de Plasma. L'import accepte aussi les exports **ckb-next** (`.ckb`, un mode = un Loadout) et **iCue** (`.cueprofile`) : seuls les boutons et les règles de fenêtre sont repris, la liste de ce qui est ignoré ou à vérifier s'affiche après l'import.
- **Boutons** : schéma de la souris (dessus + 12 boutons latéraux). Cliquez un bouton pour l'éditer : label, type d'action, touche (cliquez le champ puis appuyez sur la touche, ou choisissez-la au **clavier visuel**, dessiné selon votre layout), séquences (pas, délais, mode, « texte à taper », ou **enregistrement** des touches, clics et molette avec leurs délais réels). Rien n'est écrit avant **Enregistrer**. Touches mortes (`^`) et pavé numérique : passez par le clavier visuel.
- **RGB** : aperçu de la souris et une ligne par zone avec sa couleur fixe (code `#rrggbb`) et son intensité, et une palette. Chaque changement est enregistré aussitôt : la souris change de couleur en direct si le Loadout est actif.
- **DPI** : jusqu'à 5 paliers (DPI et couleur de l'indicateur), le **palier par défaut** (appliqué dès que le Loadout devient actif : c'est lui qui fixe le DPI si DPI+ et DPI− sont remappés), le DPI du sniper, la hauteur de décollage (ignorée sur la `1be3`) et la correction d'angle. Chaque changement est enregistré aussitôt ; un Loadout qui ne règle pas encore le DPI affiche des paliers proposés, enregistrés au premier changement.
- **Réglages** (engrenage en bas à gauche, accessible depuis toutes les pages) : polling rate de la souris (reconnecte la souris, vaut pour tous les Loadouts), **Loadout de repli** (remis en quittant un jeu) et bulle de notification quand le Loadout change avec la fenêtre, layout clavier (automatique ou forcé), thème (système, sombre ou clair), couleur d'accent (pastilles ou couleur personnalisée), taille du texte, langue, démarrage du démon à l'ouverture de session et fermeture dans la zone de notification (les deux cochées : l'interface démarre aussi avec la session, cachée dans la zone, sans ouvrir de fenêtre), **Redémarrer** le démon en cas de souci, l'**Arrêter** ou le **Démarrer**, **Sauvegarder… / Restaurer…** tous les Loadouts et réglages en un seul fichier (avant de tout remplacer, l'état actuel est copié dans `~/.config/addr/backups/`), recherche des mises à jour (**Vérifier** maintenant). Appliqués aussitôt, sans relancer.
- Toute modification faite ailleurs (CLI, éditeur de texte) apparaît aussitôt.

Les mêmes réglages, et les couleurs du thème, dans `~/.config/addr/config.toml` :
```toml
language = "en"          # fr ou en ; absent = langue du système (français par défaut)
check_updates = false    # ne plus chercher de mise à jour sur GitHub (défaut : true)

[theme]
base = "light"           # dark (défaut) ou light
accent = "#e05a2f"       # remplace une valeur du thème
radius = 10
```
Valeurs modifiables : couleurs `bg`, `surface`, `surface_alt`, `border`, `text`, `text_muted`, `accent`, `accent_text`, `success`, `warning`, `danger`, `danger_text` (`"#rrggbb"`) ; tailles `radius` (0–32), `spacing` (2–32), `font_size` (8–32). Une valeur invalide est ignorée et signalée (`addr-gui` lancé dans un terminal), les autres s'appliquent.

### Loadout selon la fenêtre active (KDE Plasma, GNOME, Hyprland, Sway)
Un Loadout s'applique tout seul quand la fenêtre d'un jeu prend le focus. Quand vous la quittez, le Loadout choisi à la main (`addr loadout use`, souvent « Défaut ») revient. Le démon ne réagit qu'aux changements de focus, sans polling, et reconnaît le bureau tout seul :
- **KDE Plasma** : rien à installer, le démon charge un petit script dans KWin à son démarrage et le retire à son arrêt.
- **GNOME** (45 et plus) : une extension « ADDR window detection » est installée avec ADDR et activée par le démon. GNOME ne la voit qu'à l'ouverture de session suivante : **déconnectez-vous puis reconnectez-vous une fois** après l'installation.
- **Hyprland, Sway** : rien à installer, le démon lit les événements du compositeur.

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

## Désinstallation
Tout retirer, paquet et installation depuis les sources, sans laisser de trace (`dpkg -l addr` ne renvoie plus rien) :
```sh
sudo addr-uninstall            # avec le paquet installé
sudo scripts/uninstall-all.sh  # sinon, depuis les sources (même script)
```
Le démon s'arrête (la souris retrouve ses réglages) et ckb-next est rétabli s'il avait été coupé. Seule question : supprimer aussi vos Loadouts (`~/.config/addr`) ; par défaut, ils sont conservés.

Installation depuis les sources uniquement : `scripts/uninstall-user.sh` (démon, commandes, menu) puis `sudo scripts/uninstall.sh` (règle udev).

## Licence
GPL-3.0-or-later (voir `LICENSE`).
