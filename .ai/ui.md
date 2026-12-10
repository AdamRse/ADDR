# Spec UI (`addr-gui`, Slint)

## Principes
- Ne tourne que quand la fenêtre est ouverte. Fermer la fenêtre = quitter le processus (pas de tray). Le démon fait le reste.
- Démarrage < 300 ms, redessin seulement sur événement.
- L'UI évoluera : la navigation repose sur un **registre de pages** (id, titre, icône, composant). Ajouter une page = un composant + une entrée dans le registre.
- Textes traduisibles (`@tr`), français par défaut, anglais ensuite.

## Cadre (étape 8)
- Barre latérale : nom, pages du registre, version du démon.
- Barre d'état en haut, en direct : souris (connue seulement avec le démon), démon, fenêtre active, sélecteur du Loadout actif.
- Bandeaux sous la barre d'état : bus introuvable, démon arrêté (bouton « Démarrer le démon »), erreur (bouton « Fermer »).
- Langue : celle du système, ou `language` dans `config.toml` (`fr`, `en`).

## Pages
1. **Loadouts** : liste, Loadout actif, créer/dupliquer/renommer/supprimer, règles de fenêtre associées (avec bouton « capturer la fenêtre active »), import/export de fichier.
2. **Boutons** : schéma de la souris avec ses boutons cliquables (clic gauche/droit grisés). Éditeur de binding : label, type d'action, capture de touche, clavier visuel selon le layout, éditeur de séquence (pas, délais, mode de répétition). Layout actif affiché.
3. **RGB** : zones, couleur, effet, aperçu.
4. (à venir) DPI, Réglages.

## Thème
- Un `global Theme` Slint expose des propriétés (`bg`, `surface`, `text`, `text-muted`, `accent`, `danger`, `radius`, `spacing`, `font-size`…), l'équivalent des variables CSS.
- Les valeurs viennent de `[theme]` dans `config.toml` : `base = "dark"|"light"` puis remplacements par clé (liste : `addr_core::Theme::KEYS`). Thème sombre par défaut. Fichiers de thème importables : à venir.
- Tailles dérivées (`font-size-small`, `font-size-title`, `icon-size`, `sidebar-width`) calculées depuis `font-size`.
- Aucune couleur ni taille en dur dans les composants : toujours passer par `Theme`.
