# Premiers pas

Ce guide crée une table, la modifie et valide la migration. Il suppose un
PostgreSQL local avec un superutilisateur `postgres`.

## 1. Préparer les bases

```bash
createdb -U postgres myapp

export DATABASE_URL="postgres://postgres:postgres@localhost/myapp"
export SHADOW_DATABASE_URL="postgres://postgres:postgres@localhost/myapp_shadow"
export ROOT_DATABASE_URL="postgres://postgres:postgres@localhost/postgres"
```

La base shadow n'a pas à exister : pgmigrate la crée. N'y mettez rien
d'important, car elle est effacée régulièrement.

## 2. Créer le projet

```bash
pgmigrate init
```

```text
.gmrc                    # configuration
migrations/
├── committed/           # migrations validées, à ne plus modifier
└── current.sql          # migration en cours d'écriture
```

## 3. Écrire du SQL

Lancez `pgmigrate watch` dans un terminal, puis remplacez le contenu de
`migrations/current.sql` :

```sql
drop table if exists users;

create table users (
  id bigint generated always as identity primary key,
  email text not null unique
);
```

La table est créée dès la sauvegarde. Ajoutez une colonne, sauvegardez : la
table est recréée avec. C'est le rôle du `drop table if exists` : la migration
est rejouée à chaque modification, elle doit donc pouvoir s'exécuter plusieurs
fois.

Une erreur est affichée avec son emplacement, et `watch` attend la correction :

```text
🛑 Error occurred at line 5, column 9 of "current.sql":
|   
|   create table users (
|     id bigint generated always as identity primary key,
|     email txt not null unique
| ----------^
| 42704: type "txt" does not exist
```

## 4. Valider la migration

```bash
pgmigrate commit -m "Add users"
```

La base shadow est recréée, toutes les migrations y sont rejouées, puis la
migration est appliquée à la base principale. Elle se trouve maintenant dans
`migrations/committed/000001-add-users.sql`, et `current.sql` est de nouveau
vide.

Ajoutez le dossier `migrations/` et `.gmrc` à Git.

## 5. Corriger une migration validée

Tant que la migration n'a pas été partagée :

```bash
pgmigrate uncommit    # la ramène dans current.sql
```

Une fois appliquée ailleurs, elle ne doit plus changer : écrivez-en une
nouvelle.
