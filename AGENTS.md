# AGENTS.md — ADDR

Configurateur Linux pour la souris Corsair Scimitar RGB Elite (`1b1c:1b8b`). Remplace iCUE et ckb-next.

## Langue
- Réponses à l'humain et commentaires de code : **français**.
- Code, identifiants, messages de commit, noms de branches : **anglais**.
- L'humain est développeur web, pas développeur système : vulgariser, et toujours recommander une option.

## Docs (`.ai/`)
| Fichier | Contenu | Quand le lire |
|---|---|---|
| `roadmap.md` | Étapes, statut, livrables | Toujours |
| `architecture.md` | Stack, structure, conventions, budget perf | Toujours |
| `decisions.md` | Choix techniques passés + questions ouvertes | Toujours |
| `specs.md` | Fonctionnel : Loadouts, bindings, layouts, fenêtres | Toute étape fonctionnelle |
| `ui.md` | Spécification de l'interface graphique | Étapes GUI |
| `protocol.md` | Protocole HID de la souris | Étapes qui touchent la souris |
| `progress.md` | Passation temporaire d'une étape en cours | **S'il existe, le lire en premier** |

`.tmp/` (ignoré par git) : brouillons, captures, sauvegardes.

## Workflow quand on te demande « Fais l'étape N »
1. **Lire** : `progress.md` s'il existe, puis `roadmap.md`, `architecture.md` et `decisions.md`, puis les docs liées à l'étape et le code concerné.
2. **Analyser** : état réel du dépôt (`git status`, `git log`, tests), prérequis, risques, ambiguïtés.
3. **Questionner** : un formulaire (outil de questions), en termes simples, chaque question avec une option recommandée et justifiée. Ne pas poser de question dont la réponse est déjà dans les docs.
4. **Planifier** : découper l'étape en blocs. Pour chaque bloc : objectif, fichiers touchés, test de validation. Présenter le plan puis enchaîner sans attendre, sauf si l'humain doit agir (sudo, manipulation physique).
5. **Brancher** : `git switch -c stage/NN-slug` depuis `master` à jour, ou reprendre la branche indiquée dans `progress.md`.
6. **Coder** bloc par bloc. Après chaque bloc : `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, plus un test matériel si c'est pertinent. Un commit par fonctionnalité.
7. **Autonomie** : décider seul des choix techniques qui respectent les docs. Ne s'arrêter (avec un formulaire) qu'en cas de problème bloquant ou de conflit entre consignes.
8. **Étape trop longue** : s'arrêter à la fin d'un bloc, puis écrire `.ai/progress.md` (modèle ci-dessous), commit et push.
9. **Fin d'étape** : tous les tests passent. Mettre à jour `roadmap.md` (statut), `decisions.md` (nouveaux choix), `architecture.md`/`specs.md`/`protocol.md` si besoin, `README.md` (installation et tests humains). Supprimer `progress.md`. Commit puis `git push -u origin <branche>`. **Ne jamais merger ni ouvrir de PR** : c'est l'humain qui s'en charge. S'il n'y a pas de remote, demander l'URL.
10. **Résumé final** à l'humain : ce qui a été fait, les tests manuels à faire (renvoyer au README), les points en suspens.

## Modèle `progress.md`
```
# Progress — Étape NN (branche stage/NN-slug)
## Fait (blocs + commits)
## Reste (blocs détaillés, fichiers, pièges)
## État : tests OK/KO, travail non commité, hypothèses en cours
```

## Matériel (la souris est la souris principale de l'humain)
- Détection automatique, sans jamais demander : `lsusb -d 1b1c:1b8b` ou `grep -l 1B8B /sys/class/hidraw/*/device/uevent`. Si elle est absente, sauter les tests matériels et le signaler.
- **Interdits** : flasher le firmware, envoyer des commandes inconnues en écriture vers la mémoire interne sans les avoir documentées dans `protocol.md`, remapper le clic gauche ou le clic droit.
- Avant toute écriture en mémoire interne : sauvegarder l'état lu dans `.tmp/backup/`.
- Un grab evdev ou un mode logiciel doit toujours se libérer : timeout dans les tests, libération sur Drop/signal. Ne jamais laisser le pointeur inutilisable.
- `sudo` : l'agent ne le lance pas. Il donne la commande exacte à l'humain et l'ajoute au README si elle est permanente.

## Règles de code (détails dans `architecture.md`)
- Rust stable, workspace Cargo. Pas d'`unwrap()`/`expect()` hors tests et `main`.
- Tout est piloté par événements : **aucun polling**, aucune boucle active. 0 % CPU au repos.
- Extensible : nouvelles actions, pages et fonctions ajoutées sans refonte (enums ouverts, traits, registres).
- Tests unitaires pour la logique pure, tests matériels marqués `#[ignore]` (lancer avec `cargo test -- --ignored`).
- Docs IA : concises, sans redite, et à jour à la fin de chaque étape.
