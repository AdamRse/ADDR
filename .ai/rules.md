# Règles en vigueur

Résumé des décisions à respecter, par zone : lire « Générales » et la zone touchée. `D<n>` = détail et raison, au besoin : `grep '^- D<n> ' .ai/history/decisions.md`.

## Générales
- Espace utilisateur seulement, pas de module noyau ; accès sans root par la règle udev (D2, D9, D17).
- Ce que la souris sait faire passe par elle ; le démon ne fait que le reste (D3, D15).
- `addr-core` reste sans dépendance système ; la table des keycodes est générée et versionnée (D23).
- `unsafe` interdit, sauf dérogation locale justifiée en commentaire (D14, D32, D45).
- Licence GPL-3.0-or-later, dépendances compatibles (D10). MSRV 1.95 (D54).
- ckb-next doit être arrêté pendant l'usage d'ADDR (D19).

## Loadouts et format de fichier
- Accès uniquement par `addr_core::Store` : validation stricte, champs inconnus refusés, écriture atomique (D24).
- Identifiant = slug du nom, jamais modifié au renommage ; noms uniques sans tenir compte de la casse (D20, D22).
- « Défaut » existe toujours, renommable, non supprimable (D21).
- Nouveau champ optionnel : pas de nouvelle version du format. Changement de sens : migration (D49, D62).
- Loadout de base (choix manuel, enregistré) ≠ Loadout actif (règle de fenêtre, jamais écrit sur disque) (D51).
- Export = archive `.addr` seulement (un ou plusieurs Loadouts, images comprises) ; import tout ou rien (D91).
- Import ckb-next / iCue : boutons et règles de fenêtre seulement, tout le reste ignoré et signalé ; règle par titre ou programme → « contient » approximé, signalé (D69).

## Layouts et touches
- Touches stockées en position physique, affichées selon le layout (D6). Texte converti en keycodes à l'enregistrement (D44).
- Le layout réglé à la main est prioritaire sur la détection (D26).
- Texte → touches : frappe directe d'abord, sinon touche morte ; jamais Verr. Maj ni NumLock (D27).

## Souris et protocole
- Lectures par `nxp::query` ; chaque écriture est ajoutée une à une, après vérification dans `protocol.md` (D18).
- DPI et couleurs en **valeurs actives** (D40, D46, D62). Seule écriture en mémoire interne : les couleurs enregistrées, sur demande explicite (« Enregistrer dans la souris », `addr rgb save`) (D78). Le polling rate fait exception : global, conservé par la souris, et chaque changement la reconnecte (D47, D53).
- Réglages d'origine relevés avant la première écriture, rétablis au détachement (D46).
- `07 04 01` remet tous les réglages actifs d'origine. Ordre d'application : remap, retour au profil si besoin, DPI, couleurs (D46, D62).
- Couleurs fixes seulement, toujours pilotées par le démon ; `[rgb]` absent ou vide = couleurs enregistrées dans la souris, lues à l'attachement et à chaque `reload` (blanc si illisibles, 1be3) (D62, D78).
- Intensité des LED logicielle : couleur assombrie avant l'envoi, aucune commande matérielle (D79).
- 1b8b : toujours en mode logiciel des boutons (couleurs fixes, D78) ; jamais `07 05 02`, qui éteint les LED (D76).
- Juste après un branchement, la souris met ~0,5 s à répondre (D35).
- Tests matériels sérialisés par un verrou (D48).
- Canal de commande ouvert une fois par attachement (`link.rs`), purgé avant chaque usage, fermé au détachement ; jamais rouvert par opération (D80).
- Choix selon le modèle seulement dans `addr-device` : `Model` (dont `fixed_buttons`), `addr_device::open` → `Box<dyn Mouse>` ; capacité absente = `Error::Unsupported`. Seule exception : `ModelApplier` du démon, qui aiguille vers `apply`/`apply_bragi` (D92).
- 1be3 (Bragi) : mode matériel tant que seuls des latéraux sont remappés ; sinon mode logiciel, paliers tenus par le démon (Loadout, sinon 400/800/1600/3200/6400). Clic molette non remappable, lift ignoré (D70).

## Démon et remap
- Budget : RSS < 5 Mo, marge ~0,1 Mo (D52, D63). Mesurer avec le profil `daemon` après tout ajout.
- Une seule instance : nom D-Bus pris avant de toucher à la souris (D30).
- Le nœud du pointeur n'est jamais grab : molette haut/bas non remappables (D15, D38).
- Mode matériel si seuls des latéraux sont remappés ; mode logiciel seulement pour DPI± et clic molette (D38). Clics gauche/droit toujours forcés en HID, retour au mode matériel à l'arrêt et à l'attache (D39).
- Séquences annulables, tour de boucle ≥ 10 ms, tout est relâché au changement de Loadout ; aucun calcul ni allocation à l'appui (D43).
- Hotplug : tout événement udev relance une lecture de sysfs, seules les transitions comptent (D31).
- Sortie de veille (`PrepareForSleep(false)` de logind) : souris libérée puis rattachée, Loadout réappliqué (D91).
- Fenêtres : script KWin chargé par `addrd`, rien à installer ; GNOME : extension installée par le paquet, activée par `addrd` ; Hyprland, Sway : sockets du compositeur ; démon lancé avant le compositeur : attente inotify de son socket ; règles indexées en mémoire, aucune lecture de fichier au focus (D50, D51, D85).
- Après toute modification d'un backend de fenêtre : `scripts/window-backends/run.sh` (Docker, compositeurs sans écran) (D85).
- Contrat D-Bus dans `addr-ipc` seulement (D29).
- `Exec` : jamais de shell ; lancé par `systemd-run --user` (unité à part, hors du durcissement d'`addrd`), lancement direct en repli ; import d'un Loadout avec commandes confirmé (`ImportOptions::allow_commands`) (D83).

## GUI
- Slint, rendu logiciel seul, composants maison stylés par `Theme`, pas de `std-widgets` (D54).
- Textes source en français (`@tr`) et traduction anglaise obligatoire ; une erreur Rust = un type + un détail, la phrase est rédigée dans Slint (D55).
- Thème tolérant : une entrée invalide est ignorée et journalisée (D56).
- Toute écriture de fichier passe par le thread client, puis `Reload` du démon (D57, D59).
- L'éditeur de binding valide tout le brouillon avant l'envoi, avec Enregistrer/Annuler (D59).
- Dialogues de fichiers par le portail XDG, sans dépendance (D58).
- Action destructrice en rouge (`Button { danger: true; }`, `IconButton { tone: Theme.danger; }`) ; zones empilées séparées par `Separator` (trait court), pas de séparation verticale (D86).
- Images : originaux dans `images/logos/`, `images/layers/` et `images/actions/`, versions réduites (taille max = la plus grande affichée) générées dans `images/icons/` par `scripts/resize-images.sh` ; seules ces dernières sont embarquées ou installées (D72).
- Modèle d'un `for` déjà affiché : mis à jour en place (`sync_rows`), jamais remplacé (recrée les lignes, coupe glissé et saisie). Page à curseurs : `mouse-drag-pan-enabled: false`, jamais basculé pendant un geste (D81).
- Enregistreur de séquence : capture dans la fenêtre seulement, délais réels à la ms, remplace les pas (D84).
- Page DPI : un seul DPI par palier (X = Y) ; modifier un palier retire son `dpi_y` (D71).
- Réglages globaux : panneau ouvert par l'engrenage, hors registre des pages ; écrits aussitôt dans `config.toml`, appliqués à chaud depuis la config relue (D75).
- Ordre des Loadouts dans toute l'interface : `default` en tête (isolé par un `Separator` dans la liste), favoris, autres, puis nom sans casse (`client::display_order`) ; `loadout_next`/`loadout_prev` gardent l'ordre des identifiants (D87, D89, D90).
- Image de profil : fichier `<id>.png` à côté du `.toml` (jamais dans le TOML), préparée par la GUI (`picture.rs`) (D88).
- Une seule interface à la fois (nom D-Bus) ; icône de la zone de notification seulement avec `close_to_tray`, sinon fermer quitte (D77).
- Ouverture de session : l'interface (`--autostart`) ne reste, cachée dans la zone, qu'avec démon au démarrage + `close_to_tray` ; elle n'affiche jamais sa fenêtre et quitte sans zone (D93).

## Paquet et installation
- `.deb` par `scripts/build-deb.sh` ; `addrd` vient du profil `daemon` (D63, D64).
- `~/.config/addr` jamais touché par le paquet, même en purge ; seul `addr-uninstall` propose de l'effacer (non par défaut) (D65, D68).
- Installation par `dpkg -i` sans question : ckb-next coupé puis rétabli à la suppression ; désinstallation complète par `addr-uninstall` (D68).
- Sur un paquet installé (`preinst`) : plus récent = mise à jour, même version = réinstallation (confirmée seulement avec un terminal), plus ancien = refus ; GUI ouverte périmée = bandeau (D73).
- Paquet et installation de développement exclusifs (D66).
- Démarrage à l'ouverture de session par `addr-autostart.target` (activée globalement par le paquet), coupé par utilisateur en la masquant ; `addrd.service` n'a pas de `WantedBy` (D77).
- Après toute modification du paquet : `scripts/test-deb.sh` (Docker) (D67).
- Release publiée par le workflow `release` (Ubuntu 22.04) quand la version de `Cargo.toml` change sur `master` ; version préparée par `scripts/release.sh` sur une branche `release/v<version>` (PR mergée à la main), jamais de `.deb` dans git. La GUI d'un paquet installé vérifie une fois à l'ouverture (`check_updates`), installe par `pkexec apt-get` après contrôle de `SHA256SUMS` ; un échec de vérification est affiché (D74).
- Aucune adresse personnelle publiée : `Maintainer` = noreply GitHub (D64).
