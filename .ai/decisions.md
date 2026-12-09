# Décisions

Format : `D<n> — choix — raison`. Ajouter les nouvelles en bas, ne jamais supprimer (marquer « remplacée par Dn »).

- D1 — Rust stable — performances, sûreté, erreurs du compilateur utiles pour le codage par IA.
- D2 — Espace utilisateur (hidraw/evdev/uinput), pas de module noyau — sûr, aucune recompilation lors des mises à jour du noyau.
- D3 — Mémoire interne d'abord, démon dormant `addrd` seulement pour fenêtres/macros — exigence « transparent, 0 ressource ».
- D4 — CLI d'abord, GUI Slint ensuite — tests rapides ; Slint est léger et son DSL est proche du HTML/CSS.
- D5 — Terme « Loadout » pour les profils de jeu — vocabulaire gaming, évite la confusion avec les slots matériels de la souris.
- D6 — Touches stockées en position physique (keycode), affichées via xkbcommon — fiabilité AZERTY/QWERTY/QWERTZ.
- D7 — Fenêtre active sous KDE Wayland via un script KWin → D-Bus — seule méthode fiable sous Wayland, et événementielle.
- D8 — Nom « ADDR », bins `addr`, `addrd`, `addr-gui`.
- D9 — Accès sans root via une règle udev `TAG+="uaccess"` (hidraw de la souris + `/dev/uinput`).
- D10 — Licence GPL-3.0-or-later — exigence libre et open source ; copyleft compatible avec ckb-next (GPL-2.0-or-later) et OpenRGB (GPL-2.0-or-later).
- D11 — Branche principale `master` (créée par l'humain).

- D12 — Remote `origin` = `git@github.com:AdamRse/ADDR.git` — configuré par l'humain.
- D13 — Édition Rust 2024, MSRV 1.85, `Cargo.lock` versionné — projet de binaires, builds reproductibles.
- D14 — Lints workspace : `unsafe_code = "deny"` (dérogation locale `#[allow]` justifiée en commentaire si un ioctl l'exige), `clippy::unwrap_used`/`expect_used` en warn (bloquants via `-D warnings` ; autorisés dans les tests via `clippy.toml`, `#[allow]` explicite dans `main`), `missing_docs` en warn — applique les règles de code d'AGENTS.md automatiquement.

## À confirmer avec l'humain (le premier agent concerné pose la question)
- Accès à Windows + iCUE pour des captures USB (étape 1, seulement si les sources ne suffisent pas).
