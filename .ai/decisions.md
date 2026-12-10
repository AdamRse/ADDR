# Décisions

Format : `D<n> — choix — raison`. Ajouter les nouvelles en bas, ne jamais supprimer (marquer « remplacée par Dn »).

- D1 — Rust stable — performances, sûreté, erreurs du compilateur utiles pour le codage par IA.
- D2 — Espace utilisateur (hidraw/evdev/uinput), pas de module noyau — sûr, aucune recompilation lors des mises à jour du noyau.
- D3 — Mémoire interne d'abord, démon dormant `addrd` seulement pour fenêtres/macros — exigence « transparent, 0 ressource ». Précisée par D15.
- D4 — CLI d'abord, GUI Slint ensuite — tests rapides ; Slint est léger et son DSL est proche du HTML/CSS.
- D5 — Terme « Loadout » pour les profils de jeu — vocabulaire gaming, évite la confusion avec les slots matériels de la souris.
- D6 — Touches stockées en position physique (keycode), affichées via xkbcommon — fiabilité AZERTY/QWERTY/QWERTZ.
- D7 — Fenêtre active sous KDE Wayland via un script KWin → D-Bus — seule méthode fiable sous Wayland, et événementielle.
- D8 — Nom « ADDR », bins `addr`, `addrd`, `addr-gui`.
- D9 — Accès sans root via une règle udev `TAG+="uaccess"` (hidraw de la souris + `/dev/uinput`).
- D10 — Licence GPL-3.0-or-later — exigence libre et open source ; copyleft compatible avec ckb-next (GPL-2.0-or-later) et OpenRGB (GPL-2.0-or-later).
- D11 — Branche principale `master` (créée par l'humain).

- D12 — Remote `origin` = `git@github.com:AdamRse/ADDR.git` — configuré par l'humain.
- D13 — Édition Rust 2024, MSRV 1.85 (MSRV remplacée par D25), `Cargo.lock` versionné — projet de binaires, builds reproductibles.
- D14 — Lints workspace : `unsafe_code = "deny"` (dérogation locale `#[allow]` justifiée en commentaire si un ioctl l'exige), `clippy::unwrap_used`/`expect_used` en warn (bloquants via `-D warnings` ; autorisés dans les tests via `clippy.toml`, `#[allow]` explicite dans `main`), `missing_docs` en warn — applique les règles de code d'AGENTS.md automatiquement.
- D15 — Mémoire interne pour DPI, lift, angle snap et couleurs ; remaps de boutons, macros et séquences via `addrd` (grab du nœud evdev « Keyboard » + uinput) — aucune commande publique ne stocke de remap dans la souris, pas de Windows/iCUE pour en capturer (réponse de l'humain, étape 1). Le pointeur reste sur un nœud distinct et n'est jamais grab.
- D16 — `hidapi` (backend `linux-native`) ouvert par chemin, découverte désactivée (`disable_device_discovery`) ; les nœuds sont trouvés en lisant sysfs — détection instantanée, sans droits, sans énumération.
- D17 — La règle udev donne aussi `uaccess` sur les nœuds evdev de la souris — nécessaire pour lire/grab les boutons sans root. Limité à cette souris et à l'utilisateur de la session active.
- D18 — Toute lecture du protocole passe par `nxp::query` (CMD_GET uniquement) ; chaque écriture sera ajoutée individuellement après vérification dans `protocol.md` — garde-fou contre l'écriture de commandes inconnues.
- D19 — ckb-next doit être arrêté pendant l'usage d'ADDR (il met la souris en mode logiciel et lit les mêmes interfaces) — `sudo systemctl stop ckb-next-daemon` ; désactivation définitive laissée à l'humain une fois le remap d'ADDR disponible.
- D20 — Identifiant de Loadout = slug du nom (`counter-strike-2`), aussi nom du fichier, non stocké dans le fichier et inchangé au renommage ; doublons `-2`, `-3`… — lisible et facile à taper (choix de l'humain, étape 2).
- D21 — Loadout « Défaut » (`default.toml`) créé s'il manque, renommable, jamais supprimable ; il redevient actif si l'actif est supprimé — toujours un Loadout de repli (choix de l'humain).
- D22 — Noms de Loadout uniques (insensible à la casse). Import en conflit : renommé « Nom (2) », `--replace` écrase en gardant l'identifiant existant (choix de l'humain).
- D23 — `serde` + `toml` + `directories` dans `addr-core` ; table des keycodes générée depuis `linux/input-event-codes.h` et versionnée (`keycode_table.rs`) plutôt que dépendre d'`evdev` — `core` reste sans dépendance système.
- D24 — Validation stricte : `deny_unknown_fields` partout (limite serde : champ en trop ignoré sur les actions sans paramètre), séquences équilibrées (tout `press` a son `release`), fichiers ≤ 1 Mio, écritures atomiques (temporaire + renommage). Un fichier plus récent que le binaire est refusé.
- D25 — `zbus` 6 (features `tokio` + `proxy`, sans runtime interne) dès l'étape 3, `tokio` (`rt`) pour les appels D-Bus de la CLI ; MSRV relevée à 1.89 (exigée par zbus 6) — zbus 6 n'a plus d'API bloquante ; même pile que le futur démon, aucun thread supplémentaire. `futures_core` vient de `zbus::export` (pas de dépendance en plus).
- D26 — Détection du layout : réglage manuel (`keyboard_layout` dans `config.toml`) **prioritaire** (choix de l'humain), puis KDE D-Bus, `kxkbrc`, `XKB_DEFAULT_*`, `locale1`, `us`. KDE ne donne pas la variante : elle est reprise d'une autre source qui liste le même layout à la même position. Suivi à chaud : signaux KDE `layoutChanged`/`layoutListChanged`.
- D27 — Texte → touches : frappe directe d'abord (bloc principal avant pavé, puis moins de modificateurs), sinon touche morte + touche via la table Compose de la locale (choix de l'humain : « ê » = `^` puis `e`). Verr. Maj et NumLock jamais utilisés comme modificateurs.
- D28 — `Keymap` précalcule libellés et table des caractères à la compilation (xkbcommon, contexte sans `XKB_DEFAULT_*`, modèle `pc105`) : consultation sans FFI, type `Send + Sync`. Libellés en français pour les touches spéciales, nom evdev pour les touches sans caractère.
- D29 — Crate `addr-ipc` (noms D-Bus + proxy) partagée par démon, CLI et GUI — un seul contrat, sans que la CLI dépende du binaire du démon. Noms : `io.github.adamrse.Addr` / `/io/github/adamrse/Addr` / interface versionnée `io.github.adamrse.Addr1`.
- D30 — Une seule instance : nom D-Bus demandé **sans** remplacement (zbus remplace par défaut) et **avant** de toucher à la souris — une seconde instance s'arrête sans effet, deux démons ne pilotent jamais la souris.
- D31 — Hotplug : tout événement udev hidraw/`eventN` relance une lecture de sysfs ; la souris est prête quand ses nœuds utiles sont initialisés par udev (`is_initialized`, droits `uaccess` posés) ; seules les transitions comptent — robuste aux rafales et aux événements manqués, sans polling.
- D32 — `AsyncFd::register_with_interest` (tokio 1.54 a déprécié les constructeurs sûrs) : dérogation D14 locale et justifiée dans `hotplug.rs` (la socket udev possède son descripteur).
- D33 — Installation de développement utilisateur sans sudo (`scripts/install-user.sh` : `~/.local/bin`, `~/.config/systemd/user`), service activé à la connexion (`WantedBy=default.target`) — choix de l'humain, étape 4. `Type=dbus` : prêt quand le nom est pris. Le `.deb` (étape 11) utilisera `@BINDIR@=/usr/bin`.
- D34 — Logs : `log` + `env_logger` sans features par défaut (pas de regex ni de couleurs), sans horodatage (journald horodate).
- D35 — La vérification du firmware à l'attache est non bloquante : juste après un branchement, la souris met ~0,5 s à répondre (timeout 1 s).
- D36 — Budget mémoire : 4,8 Mo de RSS en release (dont 2,5 Mo de bibliothèques partagées), marge faible. Si l'étape 5 dépasse 5 Mo : `opt-level = "s"` pour `addr-daemon` (profil par paquet), puis réduire les features.

## À confirmer avec l'humain (le premier agent concerné pose la question)
- (aucune)
