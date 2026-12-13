# Spec UI (`addr-gui`, Slint)

## Principes
- Ne tourne que quand la fenêtre est ouverte. Fermer la fenêtre = quitter le processus, sauf avec l'option `close_to_tray` : la fenêtre est cachée, une icône de la zone de notification (StatusNotifierItem) la rouvre, son menu propose Afficher / Quitter. Une seule interface à la fois : la relancer affiche celle en cours (D77). Le démon fait le reste.
- Démarrage < 300 ms, redessin seulement sur événement.
- L'UI évoluera : la navigation repose sur un **registre de pages** (id, titre, icône, composant). Ajouter une page = un composant + une entrée dans le registre.
- Textes traduisibles (`@tr`), français par défaut, anglais ensuite.

## Cadre (étape 8)
- Barre latérale : nom, pages du registre, version du démon.
- Barre d'état en haut, en direct : souris (connue seulement avec le démon), démon, fenêtre active, sélecteur du Loadout actif.
- Bandeaux sous la barre d'état : interface périmée par une mise à jour (relancer), bus introuvable, démon arrêté (bouton « Démarrer le démon »), erreur (bouton « Fermer »).
- Langue : celle du système, ou `language` dans `config.toml` (`fr`, `en`).

## Pages
1. **Loadouts** (étape 9) : liste (nom, nombre de bindings et de règles, badge « actif », fichiers invalides en rouge) ; détail du Loadout ouvert : rendre actif, renommer, dupliquer, exporter, supprimer (fenêtre de confirmation ; « Défaut » protégé) ; règles de fenêtre modifiables en ligne (texte, « contient », casse) ; **Capturer la prochaine fenêtre** (D59) ; **Nouveau**, **Importer…** (portail XDG, D58). Le Loadout ouvert est partagé avec la page Boutons.
2. **Boutons** (étape 9) : sélecteur du Loadout modifié, schéma (dessus : clics G/D et crans de molette grisés, clic molette, DPI avant/arrière ; côté : grille 3 × 4 avec les labels, D61) et liste des bindings. Clic → éditeur pleine largeur : label, type d'action, touche (capture au clavier, D60, ou clavier visuel ISO selon le layout), modificateurs, bouton souris, sniper (DPI précis ou non), Loadout cible, séquence (mode, N, pas : appuyer/relâcher/taper, touche ou bouton souris, délai, ↑ ↓ ✕, « texte à taper », enregistreur : touches, clics et molette avec leurs délais réels ou des délais fixes, D84). **Enregistrer** valide tout avant d'écrire ; **Annuler**/✕ abandonne.
3. **RGB** (étape 10) : sélecteur du Loadout modifié ; toujours en couleurs fixes (Loadout sans couleurs : celles de la souris, mention sous l'aperçu) ; aperçu (image de la souris vue de dessus, zones colorées derrière le calque `images/layers/`, cliquables, cadre de la couleur de la zone choisie) ; une ligne par zone : pastille, nom, effet (couleur fixe, éteinte, couleur du palier pour l'indicateur DPI), code `#rrggbb` écrit dès qu'il est complet, et dessous un curseur **Intensité** 0–100 % (couleur fixe seulement) ; **Intensité générale** sous les zones (toutes les zones en couleur fixe, « variable » si elles diffèrent ; le dernier réglage prévaut) ; palette pour la zone choisie et **Appliquer à toutes les zones** (indicateur DPI compris) ; section **Mémoire de la souris** : **Importer depuis la souris** et **Enregistrer dans la souris** (démon lancé, souris lisible). Chaque changement est enregistré aussitôt (pas de bouton Enregistrer : effet visible en direct sur la souris).
4. **DPI** : sélecteur du Loadout modifié ; bascule **Réglages de la souris** / **Réglages du Loadout** (paliers proposés 400/800/1600/3200/6400, défaut 800) ; une ligne par palier : rond « palier par défaut » (appliqué à l'activation du Loadout, seul moyen de changer de DPI si DPI± sont remappés), DPI unique X = Y, couleur de l'indicateur (vide = souris), ✕ ; **Ajouter un palier** (5 max) ; sniper, lift, correction d'angle (vide = souris). Champ écrit sur Entrée ou perte du focus, enregistré aussitôt. Polling rate : Réglages.
## Réglages
- Engrenage en bas de la barre latérale, à côté de la version du démon : ouvre les Réglages **à la place** de la page courante (✕ ou un clic sur une page pour revenir). Hors du registre des pages, aucune page surlignée (D75).
- Sections en cartes : **Souris** (polling rate : réglage de la souris ou 125 à 1000 Hz, reconnecte la souris), **Changement de fenêtre** (Loadout de repli, bulle de notification), **Clavier** (layout : automatique ou forcé), **Apparence** (thème système/sombre/clair, couleur d'accent en pastilles ou « Par défaut », taille du texte, langue : système/Français/English), **Démarrage et fenêtre** (démarrage du démon à l'ouverture de session, fermeture dans la zone de notification), **Sauvegarde** (Sauvegarder…, Restaurer… après confirmation), **Mises à jour** (`check_updates`, **Vérifier**). Chaque changement est enregistré aussitôt ; thème et langue s'appliquent sans relancer, y compris après une modification à la main de `config.toml`.

## Thème
- Un `global Theme` Slint expose des propriétés (`bg`, `surface`, `text`, `text-muted`, `accent`, `danger`, `radius`, `spacing`, `font-size`…), l'équivalent des variables CSS.
- Les valeurs viennent de `[theme]` dans `config.toml` : `base = "system"|"dark"|"light"` puis remplacements par clé (liste : `addr_core::Theme::KEYS`). Par défaut `system` : préférence clair/sombre du bureau (portail XDG Settings, suivie à chaud ; sans préférence : sombre). La page Réglages écrit `accent` (+ `accent_text` lisible, blanc ou noir) et `font_size`. Fichiers de thème importables : à venir.
- Tailles dérivées (`font-size-small`, `font-size-title`, `icon-size`, `sidebar-width`) calculées depuis `font-size`.
- Aucune couleur ni taille en dur dans les composants : toujours passer par `Theme`.
