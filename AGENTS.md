# AGENTS.md — ADDR

Configurateur Linux pour la souris Corsair Scimitar RGB Elite (`1b1c:1b8b` NXP, `1b1c:1be3` Bragi). Remplace iCUE et ckb-next. L'application fonctionne : le travail porte sur les corrections et améliorations de `.ai/backlog.md`.

## Langue
- Réponses à l'humain, commentaires de code et consignes des protocoles de test : **français**.
- Code, identifiants, messages de commit, noms de branches : **anglais**.
- L'humain est développeur web, pas développeur système : vulgariser, et toujours recommander une option.

## Docs (`.ai/`) : lecture ciblée
Ne rien lire « au cas où ». Lire son entrée du backlog, « Générales » dans `rules.md`, puis **seulement** les lignes de la zone touchée :

| Zone | Code | `rules.md` | Autres sections |
|---|---|---|---|
| Loadouts, format | `addr-core` | Loadouts et format | `specs.md` : Loadouts, Binding |
| Layouts, touches | `addr-input/src/layout` | Layouts et touches | `specs.md` : Layouts clavier |
| Souris, DPI, RGB | `addr-device`, `addr-daemon/src/{dpi,rgb,apply}.rs` | Souris et protocole | `protocol.md` ; `specs.md` : DPI, RGB |
| Remap, démon, fenêtres | `addr-daemon`, `addr-input/src/remap`, `addr-ipc` | Démon et remap | `architecture.md` : Démon ; `specs.md` : Détection de fenêtre |
| GUI | `addr-gui` | GUI | `architecture.md` : GUI ; `ui.md` |
| CLI | `addr-cli` | zone de la commande | `README.md` : Utilisation |
| Paquet | `packaging`, `scripts` | Paquet et installation | `architecture.md` : Installation |

- Une section : `sed -n '/^## Démon/,/^## /p' .ai/architecture.md`. Vue d'ensemble des crates : section Structure.
- `history/` (roadmap, journal des décisions, anciens tests manuels) : ne pas lire, chercher dedans par `grep` si un point précis l'exige.
- `progress.md` : s'il existe, le lire en premier (travail interrompu).

## Workflow quand on te demande une entrée du backlog
Un agent = une entrée du backlog, traitée en entier dans la conversation. Sans précision : la première de « A corriger », sinon de « Idées ».
1. **Lire** : l'entrée et les docs ciblées, avec `git status` et `git log -5 --oneline`.
2. **Analyser** : localiser le code concerné. Bug : trouver la cause (le reproduire si possible) avant de proposer une correction.
3. **Questionner** : un seul formulaire (outil de questions), en termes simples, chaque question avec une option recommandée et justifiée. Ne pas demander ce qui est déjà dans les docs ou le code.
4. **Planifier** : une ligne par bloc (objectif, fichiers touchés, test de validation). Présenter le plan puis enchaîner sans attendre, sauf si l'humain doit agir (sudo, manipulation physique).
5. **Brancher** depuis `master` à jour : `git switch -c fix/<slug>` (bug) ou `feat/<slug>`.
6. **Coder** bloc par bloc. Bug : un test qui échoue avant la correction, quand c'est testable. Après chaque bloc : `scripts/check.sh`, plus un test matériel si c'est pertinent. Un commit par bloc cohérent.
7. **Autonomie** : décider seul des choix techniques qui respectent les docs. Ne s'arrêter (avec un formulaire) qu'en cas de problème bloquant ou de conflit entre consignes.
8. **Test avec l'humain**, si nécessaire : voir « Protocole de test ».
9. **Finir** : `scripts/check.sh` OK.
   - Backlog : supprimer l'entrée (le commit sert de trace).
   - Docs : modifier **seulement** ce qui est devenu faux (`README.md` si l'usage change). Pas de compte rendu, le message de commit suffit. Nouvelle règle durable : une ligne dans `rules.md`, et sa raison en `D<n>` à la fin de `history/decisions.md` (dernier numéro : `grep -o '^- D[0-9]*' .ai/history/decisions.md | tail -1`).
   - Nettoyer : `rm -rf outputs/`, le script de protocole (sauf s'il resservira) et `progress.md`.
   - Commit puis `git push -u origin <branche>`. **Ne jamais merger ni ouvrir de PR** : c'est l'humain qui s'en charge.
10. **Résumé final**, 10 lignes maximum : ce qui change pour l'humain, points en suspens.

Interruption forcée seulement (humain, blocage) : écrire `.ai/progress.md` (fait, reste, pièges, état des tests), commit et push.

## Économie de tokens
Chaque échange refacture tout le contexte : **peu d'échanges, peu de texte**.
- Grouper les lectures et modifications indépendantes dans un même échange ; enchaîner avec `&&`.
- Cibler : `grep -n` puis l'extrait utile, jamais un fichier de plus de 300 lignes en entier ni de relecture après modification ; `check.sh` plutôt que cargo ; autres sorties bavardes dans `outputs/x.log` puis `tail`/`grep`.
- Attendre par une commande bloquante avec timeout, pas de vérifications répétées.
- Pas de narration ni de code recopié dans les réponses, pas de sous-agent sauf demande de l'humain, une capture d'écran seulement si le rendu est en jeu (recadrée).

## Protocole de test (retour humain nécessaire)
Seulement pour ce qu'un test automatique ou une lecture de la souris ne peut pas vérifier. Un seul script `scripts/protocols/<slug>.sh` que l'humain lance, bâti sur `scripts/protocols/lib.sh` (essais numérotés, questions `o`/`n`, résultats dans `outputs/<slug>-result.log`, `trap` qui rétablit l'état d'origine, bilan final ; exemple : `scimitar-bragi.sh`) :
- Le script exécute lui-même **toutes** les commandes (compilation, démon, configuration) ; l'humain ne fait que manipuler, observer et répondre. Un `sudo` indispensable est annoncé et expliqué.
- Au début : prérequis (`need_mouse`, `need_no_ckb`), but et durée. Configuration de test séparée (`test_config`), timeout sur tout grab, `restore()` pour l'état d'origine.
- Un essai = une seule action et une question fermée, en français précis sans jargon : quel bouton, combien de fois, où regarder.
- Avant de le donner : `bash -n`, et essayer tout ce qui tourne sans l'humain. Lire d'abord le fichier de résultats, les autres sorties seulement en cas d'échec.

## Matériel (la souris est la souris principale de l'humain)
- Détection automatique, sans jamais demander : `lsusb -d 1b1c:1b8b` et `lsusb -d 1b1c:1be3`. Si elle est absente, sauter les tests matériels et le signaler.
- **Interdits** : flasher le firmware, envoyer des commandes inconnues en écriture vers la mémoire interne sans les avoir documentées dans `protocol.md`, remapper le clic gauche ou le clic droit.
- Avant toute écriture en mémoire interne : sauvegarder l'état lu dans `.tmp/backup/`.
- Un grab evdev ou un mode logiciel doit toujours se libérer : timeout dans les tests, libération sur Drop/signal. Ne jamais laisser le pointeur inutilisable.
- `sudo` : l'agent ne le lance pas. Il donne la commande exacte à l'humain et l'ajoute au README si elle est permanente.

## Règles de code
- Tout est piloté par événements : **aucun polling**, aucune boucle active. 0 % CPU au repos.
- Extensible : nouvelles actions, pages et fonctions ajoutées sans refonte (enums ouverts, traits, registres).
- Tests unitaires pour la logique pure, tests matériels marqués `#[ignore]` (lancer avec `cargo test -- --ignored`).
- Modules courts, API publiques documentées (`///` en français), commits Conventional Commits (`fix(gui): ...`).
- `unwrap`/`expect`, `unsafe`, formatage : imposés par `check.sh` (lints du workspace).

## Dossiers temporaires (ignorés par git)
- `outputs/` : sorties de commandes et résultats de la tâche en cours, effacé à la fin.
- `.tmp/` : sauvegardes de la souris et sources de référence, à conserver.
