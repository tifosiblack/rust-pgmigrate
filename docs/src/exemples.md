# Exemples de migrations

Ces exemples se suivent : chacun est une migration qui s'appuie sur les
précédentes. Ils sont exécutés, rejoués et validés par les tests du projet.

## Créer une table

```sql
{{#include exemples/01-table.sql}}
```

## Ajouter une colonne et une contrainte

La table contient déjà des données : on la modifie sans la recréer.

```sql
{{#include exemples/02-colonne.sql}}
```

## Mettre à jour une date automatiquement

```sql
{{#include exemples/03-trigger.sql}}
```

## Limiter l'accès aux lignes

L'application indique l'utilisateur courant avec
`set local app.user_id = '42'`. La règle ne s'applique ni aux superutilisateurs
ni au propriétaire de la table : connectez l'application avec un autre rôle.

```sql
{{#include exemples/04-rls.sql}}
```

## Utiliser un type énuméré

```sql
{{#include exemples/05-enum.sql}}
```

Dans une migration suivante, ajouter une valeur. Sans `--! no-transaction`, la
nouvelle valeur ne serait pas utilisable avant la fin de la migration :

```sql
{{#include exemples/06-enum-valeur.sql}}
```

## Créer un index sans bloquer les écritures

```sql
{{#include exemples/07-index-concurrent.sql}}
```

Si la création échoue en route, PostgreSQL laisse un index invalide que
`if not exists` ne remplacera pas. Supprimez-le avec
`drop index concurrently app.orders_user_id_idx` avant de recommencer.

## Insérer des données de référence

```sql
{{#include exemples/08-donnees.sql}}
```

Pour des données de développement, préférez un fichier à part, lancé avec
[`pgmigrate run`](commandes.md#run) : elles n'iront pas en production.
