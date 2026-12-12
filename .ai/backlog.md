# Backlog
Une entrée = une fonctionnalité ou une correction = un agent (une conversation).
Pas de tache terminée, la tache est supprimée dans le dernier commit.

## À faire

- **Intensité des LED** sur chaque zones dans le menu RGB. Ainsi qu'une intensité générale en bas. L'intensité générale force toutes les zones, et chaque zone peut ensuite être réglé séparément, le dernier réglage prévaut, tout s'applique en temps réel.

- **Leds arc en ciel**, ajouter la fonctionnalité pour que les leds changent de couleur selon des patterns définis par l'utilisateur. Avant de faire cette fonctionalité, il faudra vérifier que ça ne charge pas trop le démon ou le processus addr. Le démon et l'interface doivent rester très légers.

- **RGB : couleurs fixes uniquement, import et enregistrement dans la souris** (revoit D62).
  - Supprimer les boutons « Éclairage de la souris » / « Couleurs fixes » : la page RGB est toujours en couleurs fixes. Un Loadout sans `[rgb]` reçoit des couleurs par défaut, à décider (couleurs de la souris lues au moment de la création ?).
  - Option « Importer depuis la souris » : remplit les couleurs du Loadout sélectionné avec celles de la souris.
  - Option « Enregistrer dans la souris » : écrit les couleurs du Loadout sélectionné dans la mémoire interne, pour qu'elles restent quand le démon est arrêté.
  - Pièges connus (`protocol.md`) : 1b8b, couleurs stockées `0e 13 1N 01` lisibles mais différentes de l'affichage si le profil iCUE a un effet animé ; écriture `07 13 1N 01` jamais testée (à documenter et sauvegarder dans `.tmp/backup/` avant) ; la mémoire ne stocke que 4 zones (pas l'indicateur DPI, qui suit les paliers). 1be3 (Bragi) : lecture et écriture de l'éclairage enregistré inconnues, à rechercher (sources ckb-next).
  - Mettre à jour `rules.md`, `specs.md` (RGB), CLI `addr rgb` (`reset` n'a plus de sens), et D62 dans `decisions.md`.

# A corriger
- **améliorer l'apperçu graphique de la souris** dans le menu RGB. Proposer des solutions, qu'est-ce qui est possible de faire, je propose de travailler à partir de vrai images que je ferai moi même, mais je ne sais pas si l'agent peut ajuster les indicateurs visuels sur une image, à discutter.
