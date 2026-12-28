# Écrire une migration

## Pouvoir la rejouer

`watch` exécute la migration courante à chaque modification. Elle doit donner le
même résultat à chaque fois. Trois techniques suffisent presque toujours :

```sql
-- Remplacer
create or replace function hello() returns text
  language sql as $$ select 'hello' $$;

-- Supprimer, puis recréer
drop trigger if exists notify on users;

-- Ne rien faire si c'est déjà fait
alter table users add column if not exists name text;
```

> **Attention :** `drop table` puis `create table` convient à une table
> nouvelle. Sur une table déjà déployée, cela effacerait ses données : utilisez
> `alter table`.

Une migration dont seuls les commentaires ou les espaces changent n'est pas
rejouée.

## Plusieurs fichiers

Pour une grosse migration, remplacez `current.sql` par un dossier `current/`.
Les fichiers sont exécutés dans l'ordre de leur numéro :

```text
migrations/current/
├── 001-tables.sql
├── 002-fonctions.sql
└── 003-droits.sql
```

`commit` les réunit en une seule migration, et `uncommit` les sépare de nouveau.
`pgmigrate init --folder` crée directement un dossier.

## Inclure un fichier

Une fonction évolue souvent au fil de plusieurs migrations. En la gardant dans
`migrations/fixtures/`, Git montre ce qui a changé d'une version à l'autre.

`migrations/fixtures/functions/full_name.sql` :

```sql
create or replace function full_name(first text, last text) returns text
  language sql immutable as $$ select first || ' ' || last $$;
```

`migrations/current.sql` :

```sql
--!include functions/full_name.sql
```

Le contenu est copié dans la migration au moment du `commit` : modifier le
fichier ensuite ne change pas les migrations déjà validées. Un fichier inclus
peut lui-même en inclure d'autres.

## Sans transaction

Chaque migration s'exécute dans une transaction : en cas d'erreur, rien n'est
appliqué. Certaines instructions le refusent, comme
`create index concurrently`. Commencez alors le fichier par
`--! no-transaction` et n'y mettez **qu'une seule instruction** :

```sql
{{#include exemples/07-index-concurrent.sql}}
```

Cette option n'est pas disponible avec un dossier `current/`.

## Message

`pgmigrate commit -m "Add users"` nomme la migration. Le message peut aussi être
écrit à l'avance, en tête de fichier et suivi d'une ligne vide :

```sql
--! Message: Add users

create table …
```
