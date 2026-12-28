# Comparaison avec graphile-migrate

Deux versions servent de référence : la 1.4.1, dernière version stable, et la
2.0.0-rc.6, préversion qui ajoute `current` et `--!include`.

## Vitesse

Temps d'une commande complète, de son lancement à sa fin. Chaque valeur est la
médiane de 10 mesures, en millisecondes.

| Commande | pgmigrate | 1.4.1 | 2.0.0-rc.6 |
| --- | ---: | ---: | ---: |
| `status --skipDatabase` | 3 | 67 | 66 |
| `migrate`, 100 migrations à appliquer | 266 | 533 | 537 |
| `migrate`, 100 migrations déjà appliquées | 34 | 319 | 306 |
| `migrate`, 1000 migrations déjà appliquées | 38 | 435 | 418 |
| `watch --once`, migration modifiée | 93 | 317 | 315 |
| `watch --once`, migration inchangée | 63 | 318 | 310 |
| `commit`, après 100 autres migrations | 435 | 666 | 663 |

Pendant que `watch` tourne :

| Mesure | pgmigrate | 1.4.1 | 2.0.0-rc.6 |
| --- | ---: | ---: | ---: |
| De la sauvegarde à la base modifiée (ms) | 315 | 267 | 267 |
| Mémoire maximale (Mo) | 12 | 55 | 55 |

Pour lire ces chiffres :

- graphile-migrate garde ses connexions ouvertes 200 ms avant de s'arrêter. Cette
  attente explique la plus grande partie de l'écart sur les commandes courtes.
- Pendant `watch`, graphile-migrate est un peu plus rapide. Les deux outils
  attendent 200 ms que le fichier soit stable, mais pgmigrate ouvre deux
  connexions à chaque exécution et recharge les certificats du système à chaque
  fois, soit environ 27 ms par connexion.
- Les migrations du test sont petites. Plus votre SQL est long à exécuter, plus
  les deux outils se rapprochent, puisque PostgreSQL fait alors le travail.

Mesures du 28 décembre 2026 : Linux, 4 cœurs, Node.js 22.24, PostgreSQL 16.16 sur
la même machine, sans TLS.

## Conformité

Les tests lancent les mêmes commandes avec chaque outil, en partant de dossiers
et de bases identiques. Après chaque commande, ils comparent le code de sortie,
la position des erreurs SQL, les fichiers, les tables de suivi et le schéma des
deux bases. Ils vérifient aussi :

- le passage d'un outil à l'autre au milieu d'un projet ;
- les fonctions de texte (empreintes, en-têtes, noms de fichiers, variables), sur
  20 000 entrées générées pour chacune ;
- la boucle de `watch` : sauvegardes successives, rapprochées ou faites pendant
  une exécution, fichier remplacé, dossier de plusieurs fichiers, fichiers inclus ;
- les [différences voulues](graphile-migrate.md#différences) qui touchent au
  comportement des commandes.

Le texte des messages n'est pas comparé, sauf celui de `status` et de `compile`.

Pendant `watch`, chaque version de référence a un défaut que pgmigrate n'a pas :

- la 1.4.1 peut exécuter plusieurs fois une même modification, si plusieurs
  fichiers sont sauvegardés ensemble ou pendant une exécution ;
- la 2.0.0-rc.6 ne voit plus `current.sql` s'il est supprimé un moment puis recréé.

Avec plusieurs `watch` sur la même base, pgmigrate exécute chaque modification
une seule fois, alors que graphile-migrate peut l'exécuter deux fois.

## Relancer les mesures

Il faut Node.js 22 et un serveur PostgreSQL. Les bases `pgmigrate_test_*` sont
créées puis supprimées.

```bash
export TEST_ROOT_DATABASE_URL="postgres://postgres:postgres@localhost/postgres"
npm ci --prefix tests/conformance

cargo test --features conformance --test conformance
cargo bench --features conformance --bench graphile_migrate
```
