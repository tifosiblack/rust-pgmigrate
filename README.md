# pgmigrate

Outil de migrations SQL pour PostgreSQL, écrit en Rust sur le modèle de
[graphile-migrate](https://github.com/graphile/migrate) : on écrit du SQL dans
`migrations/current.sql`, il est rejoué à chaque sauvegarde, puis figé dans
`migrations/committed/` une fois prêt. Pas de retour arrière : on corrige par
une nouvelle migration.

Le format des fichiers, les empreintes, le `.gmrc` et le schéma
`graphile_migrate` sont ceux de graphile-migrate. Un projet existant peut donc
passer d'un outil à l'autre.

## Installation

Les binaires Linux (x86-64), macOS (Apple Silicon) et Windows (x86-64) sont
joints aux [versions publiées](https://github.com/tifosiblack/rust-pgmigrate/releases).

Pour compiler soi-même :

```bash
cargo install --path .
```

Sous Linux, la compilation demande les en-têtes d'OpenSSL (`libssl-dev` et
`pkg-config` sous Debian et Ubuntu).

## Démarrage

```bash
createdb myapp

export DATABASE_URL="postgres://appuser:password@localhost/myapp"
# Développement seulement. La base « shadow » est EFFACÉE à chaque commit.
export SHADOW_DATABASE_URL="postgres://appuser:password@localhost/myapp_shadow"
# Superutilisateur, sur une autre base : sert à supprimer et créer les bases.
export ROOT_DATABASE_URL="postgres://postgres:postgres@localhost/postgres"

pgmigrate init
pgmigrate watch                    # modifier migrations/current.sql
pgmigrate commit -m "Add users"    # crée migrations/committed/000001-add-users.sql
```

En production, seuls `DATABASE_URL` et `pgmigrate migrate` sont nécessaires.

## Commandes

| Commande | Rôle |
| --- | --- |
| `init [--folder]` | Crée `.gmrc` et `migrations/`. |
| `migrate [--shadow] [--forceActions]` | Applique les migrations validées en attente. |
| `watch [--once] [--shadow]` | Fait de même, puis rejoue la migration courante à chaque modification. |
| `current [--shadow] [--forceActions]` | Applique tout une seule fois, migration courante comprise. |
| `commit [-m message]` | Teste la migration courante sur la base shadow, puis la valide. |
| `uncommit` | Ramène la dernière migration validée dans la migration courante. |
| `status [--skipDatabase]` | Code de sortie : 1 si des migrations sont en attente, 2 si la courante n'est pas vide, 3 pour les deux. |
| `reset --erase [--shadow]` | **Supprime** la base, la recrée et rejoue tout. |
| `compile [fichier]` | Affiche le SQL après remplacement des inclusions et des variables. |
| `run [fichier]` | Compile puis exécute un fichier SQL. |
| `completion <shell>` | Génère l'autocomplétion du shell. |

`--config` (`-c`) choisit un autre fichier de configuration.

## Écrire une migration

- La migration courante doit être **idempotente**, car elle est rejouée souvent
  (`create or replace`, `drop … if exists`).
- Elle peut être un dossier `migrations/current/` de fichiers numérotés
  (`001-tables.sql`, `002-vues.sql`) au lieu d'un fichier unique.
- Elle s'exécute dans une transaction. Pour l'éviter, commencer par
  `--! no-transaction` et n'écrire qu'une seule instruction.
- `--!include vues/users.sql` insère `migrations/fixtures/vues/users.sql`.
- Une migration validée ne doit plus changer : son empreinte est vérifiée avant
  exécution.

## Configuration

`.gmrc` est en JSON5, et `pgmigrate init` en génère un commenté. `.gmrc.js` et
`.gmrc.cjs` sont acceptés si Node.js est installé.

| Clé | Rôle |
| --- | --- |
| `connectionString`, `shadowConnectionString`, `rootConnectionString` | Remplacent les variables d'environnement ci-dessus. |
| `databaseOwner` | Propriétaire des bases recréées. Par défaut, l'utilisateur de `connectionString`. |
| `pgSettings` | Réglages PostgreSQL appliqués à chaque connexion, comme `search_path`. |
| `placeholders` | Variables `:MAJUSCULES` remplacées telles quelles dans le SQL. `"!ENV"` lit la variable d'environnement du même nom. |
| `beforeReset`, `afterReset`, `beforeAllMigrations`, `afterAllMigrations`, `beforeCurrent`, `afterCurrent` | Fichiers SQL ou commandes à lancer à ces moments. |
| `migrationsFolder`, `blankMigrationContent`, `manageGraphileMigrateSchema` | Voir les commentaires du `.gmrc` généré. |

## Différences avec graphile-migrate

- `status` ne demande pas de base shadow.
- Un commentaire modifié dans un corps de fonction (`$$ … $$`) relance la
  migration, puisque le code stocké change.
- Un `commit` qui échoue laisse `current.sql` intact, en-têtes compris.
- `--! no-transaction` est reconnu après des en-têtes comme `--! Message:`.
- Sans `sslmode`, TLS est utilisé si le serveur le propose.
- L'option `logger` et l'utilisation comme bibliothèque Node ne sont pas
  reprises.

## Développement

```bash
cargo test    # tests unitaires

# Tests complets. Ils créent puis suppriment des bases pgmigrate_test_*.
export TEST_ROOT_DATABASE_URL="postgres://postgres:postgres@localhost/postgres"
cargo test -- --include-ignored
```

Pour publier une version, mettre à jour `version` dans `Cargo.toml`, puis
pousser l'étiquette correspondante, par exemple `v0.1.0`. Les binaires sont
alors joints à un brouillon de version, à relire puis à publier sur GitHub.
