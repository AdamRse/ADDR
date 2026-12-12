# Backlog
Une entrée = une fonctionnalité ou une correction = un agent (une conversation).
Pas de tache terminée, la tache est supprimée dans le dernier commit.

## À faire

- **Fonctionnalités pour les options** à rajouter :
  - Layout clavier : « Automatique » ou un layout forcé (keyboard_layout existe déjà dans la config).
  - Bouton « Vérifier maintenant » pour les mises à jour.
  - Loadout de repli : celui qui revient quand on quitte un jeu (aujourd’hui, le dernier choisi à la main).
  - Couleur d’accent du thème, avec une palette.
  - Theme système, en plus du choix thème clair/sombre
  - Taille du texte (le réglage font-size du thème) : utile sur un grand écran.
  - Démarrage du démon à l’ouverture de session (activer ou désactiver le service).
  - Sauvegarde et restauration de tous les Loadouts et réglages en un seul fichier.
  - Notifications : une bulle quand le Loadout change avec la fenêtre.
  - Minimiser : Au lieu de fermer la fenêtre, la minimise dans la barre d'outil (avec l'icône images/icons/sidebar-128.png)

- **Intensité des LED** sur chaque zones dans le menu RGB. Ainsi qu'une intensité générale en bas. L'intensité générale force toutes les zones, et chaque zone peut ensuite être réglé séparément, le dernier réglage prévaut, tout s'applique en temps réel.

- **RGB : couleurs fixes uniquement, import et enregistrement dans la souris** (revoit D62).
  - Supprimer les boutons « Éclairage de la souris » / « Couleurs fixes » : la page RGB est toujours en couleurs fixes. Un Loadout sans `[rgb]` reçoit des couleurs par défaut, à décider (couleurs de la souris lues au moment de la création ?).
  - Option « Importer depuis la souris » : remplit les couleurs du Loadout sélectionné avec celles de la souris.
  - Option « Enregistrer dans la souris » : écrit les couleurs du Loadout sélectionné dans la mémoire interne, pour qu'elles restent quand le démon est arrêté.
  - Pièges connus (`protocol.md`) : 1b8b, couleurs stockées `0e 13 1N 01` lisibles mais différentes de l'affichage si le profil iCUE a un effet animé ; écriture `07 13 1N 01` jamais testée (à documenter et sauvegarder dans `.tmp/backup/` avant) ; la mémoire ne stocke que 4 zones (pas l'indicateur DPI, qui suit les paliers). 1be3 (Bragi) : lecture et écriture de l'éclairage enregistré inconnues, à rechercher (sources ckb-next).
  - Mettre à jour `rules.md`, `specs.md` (RGB), CLI `addr rgb` (`reset` n'a plus de sens), et D62 dans `decisions.md`.

# A corriger
