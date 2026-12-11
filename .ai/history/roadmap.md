# Roadmap (archive, étapes 0 à 11 terminées)

> Historique. Le travail suit maintenant `.ai/backlog.md`.

Statut : `[ ]` à faire, `[~]` en cours (voir `progress.md`), `[x]` fait (branche).
Ordre imposé : chaque étape dépend des précédentes. Priorité fonctionnelle : remap des boutons.

## [x] 0 — Fondations (`stage/00-foundations`)
Dépôt déjà initialisé (`master`). `.gitignore` (`target/`, `.tmp/`), LICENSE GPL-3.0-or-later, workspace Cargo avec les 6 crates vides, profil release, `rustfmt.toml`, `clippy` sans warning. README : prérequis (rustup, paquets système : `libudev-dev`, `libxkbcommon-dev`, `pkg-config`…). Demander l'URL du remote.
Livrable : `cargo build/test/clippy` OK, premier push.

## [x] 1 — Protocole et détection (`stage/01-protocol-detection`)
Étudier les sources de référence, identifier les interfaces hidraw, lire firmware et état. Règle udev (uaccess) et installation dans `scripts/install.sh`. `addr probe` : détecte la souris (VID:PID via sysfs, pas d'énumération lente), affiche les infos. Déterminer les capacités de la mémoire interne et le mapping des 16 boutons (codes evdev émis). Remplir `protocol.md` et mettre D3 à jour si besoin.
Livrable : `addr probe` fonctionne sur la vraie souris, sans sudo.

## [x] 2 — Modèle Loadout (`stage/02-loadout-model`)
Types Loadout/Binding/Action (cf. specs), sérialisation TOML versionnée, validation (clics G/D interdits), stockage XDG, import/export, CRUD. CLI `addr loadout list|new|show|rename|use|export|import|rm`.
Livrable : tests unitaires complets.

## [x] 3 — Layouts clavier (`stage/03-keyboard-layouts`)
xkbcommon : keycode ↔ libellé selon le layout, caractère → keycode + modificateurs. Détection du layout (KDE, puis fallbacks) et suivi à chaud. CLI `addr layout`.
Livrable : tests AZERTY fr / QWERTY us / QWERTZ de.

## [x] 4 — Démon `addrd` (`stage/04-daemon`)
Service systemd utilisateur, tokio current_thread, moniteur udev (branchement/débranchement → application du Loadout actif), API D-Bus (get/set Loadout actif, reload), arrêt propre. Mesurer RSS et CPU au repos.
Livrable : démon < 5 Mo, 0 % CPU au repos, réagit au branchement.
Mesuré (release) : RSS 4,8 Mo (PSS 2,1 Mo), 1 thread, 0 tick CPU et 0 réveil en 30 s, rebranchement détecté (un seul événement par branchement).

## [x] 5 — Remap des boutons (`stage/05-button-remap`)
Implémenter le trait `Applier` du démon (`addr-daemon/src/apply.rs`). Interception (grab de l'interface des boutons latéraux, ou mode logiciel via HID), périphérique virtuel uinput, exécution des Actions : Key, MouseButton, Sequence (tous les modes), Dpi*, Loadout*. Ce que la mémoire interne sait faire passe par elle. CLI `addr bind <bouton> <action> --label`.
Livrable : remaps testés à la main par l'humain (procédure dans le README), latence non perceptible.
Fait : latéraux (grab), DPI± et clic molette (mode logiciel), molette haut/bas non remappables (D38). Testé par l'humain, latence non perceptible. Release : RSS 4,7 Mo, 1 thread, 0 % CPU au repos ; ~1 % souris en mouvement en mode logiciel seulement.

## [x] 6 — DPI et polling rate (`stage/06-dpi-polling`)
Commandes HID, paliers, sniper, couleur de l'indicateur, intégration au Loadout. CLI.
Fait : section `[dpi]` du Loadout (paliers 1–5 + couleur, palier de départ, sniper, lift, angle snap) en valeurs actives (D46), réglages d'origine rétablis ; polling rate global (D47). CLI `addr dpi`, `addr polling`. Testé sur la souris (démon + CLI). Release : RSS 4,7 Mo, 1 thread, 0 % CPU au repos.

## [x] 7 — Détection de fenêtre (`stage/07-window-detection`, part de `stage/06-dpi-polling`)
Script KWin (`packaging/kwin/`) → D-Bus `addrd`, règles `window_class`, retour au Loadout Défaut. Trait `WindowWatcher` pour les futurs backends. CLI `addr window current`.
Fait : règles inspirées de KWin (exact/contient, casse) en format v2 (D49), script chargé par le démon via `org.kde.kwin.Scripting` (D50), Loadout de base et Loadout actif (D51). CLI `addr window current|watch|list|add|rm`. Testé sous Plasma 6.7 (Wayland). Release : RSS 4,9 Mo, 1 thread, 0 % CPU au repos.

## [x] 8 — Socle GUI (`stage/08-gui-foundation`)
`addr-gui` : Slint, registre de pages, navigation, `global Theme` chargé depuis la config, i18n, client D-Bus avec fallback direct. Fichier `.desktop`.
Fait : barre latérale (registre `ui/pages/registry.slint`), pages vides, barre d'état en direct (souris, démon, fenêtre, sélecteur de Loadout actif), bandeau « démon arrêté » avec démarrage par systemd (D57), thèmes sombre/clair + `[theme]` tolérant (D56), français + anglais selon le système ou `language` (D55), `.desktop` + icône installés par `install-user.sh`. Release, rendu logiciel (D54) : fenêtre prête en ~20 ms, RSS 21 Mo, 0 % CPU au repos.

## [x] 9 — Pages Loadouts et Boutons (`stage/09-loadouts-buttons-pages`)
Cf. `ui.md` : gestion des Loadouts (import/export, règles de fenêtre), éditeur de bindings (capture de touche, clavier visuel selon le layout, séquences).
Fait : page Loadouts (CRUD, actif, règles + capture de la prochaine fenêtre, import/export par le portail XDG, D58), page Boutons (schéma dessus + grille latérale, éditeur pleine largeur avec Enregistrer/Annuler, D59), capture de touche par le texte Slint + xkbcommon (D60), clavier visuel ISO selon le layout, suivi du layout KDE, surveillance inotify des fichiers (D58). Release : fenêtre prête en ~20 ms, RSS 22,8 Mo, 0 % CPU et 0 réveil au repos. Orientation de la grille latérale à confirmer par l'humain (README, test 6).

## [x] 10 — RGB (`stage/10-rgb`)
Protocole des zones/effets, modèle, CLI, page RGB.
Fait : protocole vérifié par relecture (`07 05 02` fige l'effet du profil, `07 22` affiche les couleurs, `07 04 01` rend l'éclairage), aucun effet animé pilotable (D62). Section `[rgb]` du Loadout (5 zones, couleur fixe ou éteinte), appliquée en valeurs actives par `addrd`, éclairage de la souris rendu sans section et à l'arrêt. CLI `addr rgb`, page RGB (aperçu, zones, palette, bascule). Démon compilé en profil `daemon` (D63) : RSS 4,9–5,0 Mo, 1 thread, 0 % CPU au repos. GUI : RSS 23 Mo, 0 % CPU au repos. Zones et indicateur DPI à confirmer visuellement par l'humain (README, étape 10).

## [x] 11 — Packaging (`stage/11-packaging`)
`install.sh`/`uninstall.sh` finaux, paquet `.deb`, README complet, vérification d'installation propre.
Fait : `scripts/build-deb.sh` (dpkg-deb, dépendances par dpkg-shlibdeps, D64) → `target/deb/addr_<version>_<arch>.deb` : binaires `/usr/bin`, règle udev `/usr/lib/udev`, service utilisateur activé pour tous et (re)lancé pour les sessions ouvertes (D65), `.desktop`, icône, fiche AppStream. `scripts/test-deb.sh` : installation par apt, essais, purge sans reste dans un conteneur Docker vierge (OK sur Ubuntu 26.10, refus attendu sur Debian 13). Scripts de développement conscients du paquet (D66). README réorganisé (paquet d'abord). Installation réelle (postinst/prerm sur la session) à confirmer par l'humain (README, étape 11).
