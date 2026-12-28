# pgmigrate

pgmigrate gère l'évolution du schéma d'une base PostgreSQL avec de simples
fichiers SQL. Il est écrit en Rust, sur le modèle de
[graphile-migrate](https://github.com/graphile/migrate).

Le principe tient en trois étapes :

1. Vous écrivez du SQL dans `migrations/current.sql`. Avec `pgmigrate watch`, il
   est appliqué à votre base de développement à chaque sauvegarde.
2. Quand le résultat vous convient, `pgmigrate commit` teste la migration sur
   une base vierge, puis la fige dans `migrations/committed/`.
3. En production, `pgmigrate migrate` applique les migrations figées qui
   manquent.

Il n'y a pas de retour arrière : une erreur déjà déployée se corrige par une
nouvelle migration.

## Les trois bases

| Base | Variable | Rôle |
| --- | --- | --- |
| Principale | `DATABASE_URL` | Celle de votre application. |
| Shadow | `SHADOW_DATABASE_URL` | Vérifie que toutes les migrations passent en partant de zéro. **Elle est effacée à chaque `commit`.** |
| Root | `ROOT_DATABASE_URL` | Connexion d'un superutilisateur à une autre base, pour supprimer et créer les deux premières. |

La production n'a besoin que de `DATABASE_URL`.

Pour essayer, suivez les [premiers pas](premiers-pas.md).
