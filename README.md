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

La compilation demande Rust 1.95 ou plus récent et, sous Linux, les en-têtes
d'OpenSSL (`libssl-dev` et `pkg-config` sous Debian et Ubuntu).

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

## Documentation

La [documentation](https://tifosiblack.github.io/rust-pgmigrate/) contient un
guide pas à pas, des exemples de migrations, la configuration et le détail des
commandes. Ses sources sont dans [`docs/src`](docs/src/SUMMARY.md).

## Développement

```bash
cargo test    # tests unitaires

# Tests complets. Ils créent puis suppriment des bases pgmigrate_test_*.
export TEST_ROOT_DATABASE_URL="postgres://postgres:postgres@localhost/postgres"
cargo test -- --include-ignored

# Conformité et vitesse face à graphile-migrate, avec Node.js 22
npm ci --prefix tests/conformance
cargo test --features conformance --test conformance
cargo bench --features conformance --bench graphile_migrate

# Documentation, avec mdBook
mdbook serve docs
```

Pour publier une version :

1. mettre à jour `version` dans `Cargo.toml`, sur `main` ;
2. lancer [Release](https://github.com/tifosiblack/rust-pgmigrate/actions/workflows/release.yml)
   avec « Run workflow », qui prépare un brouillon avec les binaires ;
3. relire et publier le brouillon, ce qui crée l'étiquette Git.

## Licence

[MIT](LICENSE). Les parties reprises de graphile-migrate, aussi sous licence MIT,
sont créditées dans [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
