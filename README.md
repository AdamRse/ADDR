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
   - `libxkbcommon-dev` : layouts clavier (étape 3) et GUI.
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

## Désinstallation
```sh
sudo scripts/uninstall.sh
```

## Licence
GPL-3.0-or-later (voir `LICENSE`).
