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
_À venir (étape 1 : règle udev)._

## Utilisation
_À venir._

## Tests manuels
_Procédures à suivre par l'utilisateur, ajoutées à chaque étape._

### Étape 0 — Fondations
1. `cargo build --release` se termine sans erreur.
2. `./target/release/addr` affiche `addr 0.1.0`.

## Désinstallation
_À venir._

## Licence
GPL-3.0-or-later (voir `LICENSE`).
