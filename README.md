# ADDR

Configurateur Linux léger pour la souris **Corsair Scimitar RGB Elite** : remappage des boutons, DPI, RGB, Loadouts (un par jeu) appliqués automatiquement selon la fenêtre active. Aucun module noyau, aucune ressource consommée au repos.

> 🚧 En développement. Les sections ci-dessous sont complétées à chaque étape.

## Prérequis (compilation)
1. **Rust stable** via rustup (installation utilisateur, sans sudo) :
   ```sh
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -c rustfmt -c clippy
   source "$HOME/.cargo/env"
   ```
2. **Paquets système** (Debian/Ubuntu/Kubuntu) :
   ```sh
   sudo apt install build-essential pkg-config libudev-dev libxkbcommon-dev libfontconfig-dev
   ```
   - `libudev-dev` : détection de la souris (hidapi, hotplug).
   - `libxkbcommon-dev` : layouts clavier (étape 3) et GUI. Les données `xkb-data` et `libx11-data` (tables de composition des touches mortes), installées d'office sur un bureau, servent aussi aux tests.
   - `libfontconfig-dev` : polices de la GUI (Slint).

## Compilation et vérifications
```sh
cargo build --release            # binaires dans target/release/ : addr, addrd, addr-gui
cargo test --workspace           # tests unitaires
cargo test --workspace -- --ignored   # tests matériels (souris branchée)
cargo clippy --workspace --all-targets -- -D warnings
```

## Installation
Une règle udev donne à votre session l'accès à la souris, sans sudo au quotidien. Installation, une seule fois :
```sh
sudo scripts/install.sh
```
Elle installe `/etc/udev/rules.d/70-addr.rules`. Pour vérifier : `ls -l /dev/hidraw*` doit afficher un `+` sur les nœuds de la souris.

Puis le démon `addrd` et la commande `addr`, **sans sudo**, pour votre utilisateur (à relancer après chaque mise à jour du code) :
```sh
scripts/install-user.sh
```
Il compile, copie `addr` et `addrd` dans `~/.local/bin`, installe le service `~/.config/systemd/user/addrd.service`, l'active (il démarre à chaque connexion) et le lance. Le démon dort tant que rien ne se passe (0 % CPU, < 5 Mo de mémoire) et applique le Loadout actif dès que la souris est branchée.
```sh
systemctl --user status addrd      # état du service
journalctl --user -u addrd -f      # journal en direct
systemctl --user restart addrd     # redémarrage (stop / start / reload aussi)
```

**ckb-next** : il prend le contrôle de la même souris. Arrêtez-le avant d'utiliser ADDR :
```sh
sudo systemctl stop ckb-next-daemon      # relance : sudo systemctl start ckb-next-daemon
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
Si le démon tourne, `addr loadout use` lui transmet le choix et il l'applique aussitôt ; les autres modifications lui sont signalées. Les bindings ne sont pas encore appliqués à la souris (étape 5).

### Démon
```sh
addr daemon status               # Loadout actif, souris, mémoire, threads, temps CPU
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

## Désinstallation
```sh
scripts/uninstall-user.sh      # démon et commande addr (vos Loadouts sont conservés)
sudo scripts/uninstall.sh      # règle udev
```

## Licence
GPL-3.0-or-later (voir `LICENSE`).
