# Configuration

`pgmigrate init` crée un fichier `.gmrc` commenté. Il est au format JSON5 : les
commentaires et les virgules finales sont permis. `.gmrc.js` et `.gmrc.cjs` sont
acceptés si Node.js est installé. L'option `--config` choisit un autre fichier.

## Exemple complet

```json5
{
  // Réglages appliqués à chaque connexion.
  "pgSettings": {
    "search_path": "app,public",
  },

  // Remplacés tels quels dans le SQL.
  "placeholders": {
    ":APP_ROLE": "!ENV", // lit la variable d'environnement APP_ROLE
  },

  // Extensions, installées avec le superutilisateur.
  "afterReset": ["!extensions.sql"],

  // Garde une trace du schéma dans Git, à partir de la base shadow.
  "afterAllMigrations": [
    {
      "_": "command",
      "shadow": true,
      "command": "pg_dump --schema-only --no-owner --exclude-schema=graphile_migrate --file=schema.sql \"$GM_DBURL\"",
    },
  ],

  // Données de développement.
  "afterCurrent": [
    { "_": "command", "shadow": false, "command": "pgmigrate run seed.sql" },
  ],
}
```

## Clés

| Clé | Rôle | Par défaut |
| --- | --- | --- |
| `connectionString` | Base principale. | `DATABASE_URL` |
| `shadowConnectionString` | Base shadow. | `SHADOW_DATABASE_URL` |
| `rootConnectionString` | Connexion du superutilisateur. | `ROOT_DATABASE_URL`, sinon `template1` |
| `databaseOwner` | Propriétaire des bases recréées. | L'utilisateur de `connectionString` |
| `pgSettings` | Réglages PostgreSQL de chaque connexion. | Aucun |
| `placeholders` | Variables remplacées dans le SQL. | Aucune |
| `migrationsFolder` | Dossier des migrations. | `./migrations` |
| `blankMigrationContent` | Contenu de `current.sql` après un `commit`. | `-- Enter migration here` |
| `manageGraphileMigrateSchema` | `false` pour gérer soi-même le schéma `graphile_migrate`. | `true` |

Ne mettez pas de mot de passe dans `.gmrc` s'il est dans Git : préférez les
variables d'environnement.

## Variables dans le SQL

Une variable commence par `:`, suivi de majuscules, de chiffres ou de `_`.
`:DATABASE_NAME` et `:DATABASE_OWNER` existent toujours.

```sql
grant connect on database :DATABASE_NAME to :APP_ROLE;
grant usage on schema app to :APP_ROLE;
```

La valeur est insérée **sans aucun échappement** : n'y mettez que des valeurs de
confiance. `pgmigrate compile fichier.sql` affiche le résultat.

## Actions

| Clé | Moment |
| --- | --- |
| `beforeReset`, `afterReset` | Avant la suppression de la base, et juste après sa création. |
| `beforeAllMigrations`, `afterAllMigrations` | Autour des migrations validées, s'il y en a à appliquer. |
| `beforeCurrent`, `afterCurrent` | Autour de la migration courante, si elle a changé. |

Une action s'écrit de trois façons :

- `"fichier.sql"` exécute ce fichier du dossier `migrations/` ;
- `"!fichier.sql"` fait de même avec le superutilisateur, uniquement dans
  `beforeReset` et `afterReset` ;
- `{ "_": "command", "command": "…" }` lance une commande.

Dans un objet, `"shadow": true` ou `false` limite l'action à la base shadow ou à
la base principale.

Une commande reçoit ces variables d'environnement :

| Variable | Contenu |
| --- | --- |
| `GM_DBURL` | Adresse de la base concernée. |
| `GM_DBNAME`, `GM_DBUSER` | Son nom et son utilisateur. |
| `GM_SHADOW` | `1` pour la base shadow, absente sinon. |

`DATABASE_URL` y est volontairement inutilisable, pour ne pas viser la mauvaise
base : utilisez `GM_DBURL`. `pgmigrate run` le fait tout seul.

## Connexion

```text
postgres://utilisateur:motdepasse@hote:5432/base
postgres://utilisateur@/base?host=/var/run/postgresql
```

Les parties absentes viennent de `PGHOST`, `PGPORT`, `PGUSER` et `PGPASSWORD`.
Encodez les caractères spéciaux du mot de passe (`@` devient `%40`).

| `sslmode` | Effet |
| --- | --- |
| absent | TLS si le serveur le propose, sans vérifier le certificat. |
| `disable` | Pas de TLS. |
| `require`, `verify-ca`, `verify-full` | TLS obligatoire, certificat vérifié. |
| `no-verify` | TLS obligatoire, certificat non vérifié. |

Pour une autorité privée, ajoutez `sslrootcert=/chemin/ca.crt`. Avec
`uselibpqcompat=true`, `require` et `verify-ca` se comportent comme dans `psql`.
