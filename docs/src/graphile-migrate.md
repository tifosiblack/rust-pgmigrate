# Venir de graphile-migrate

pgmigrate reprend le format des fichiers, les empreintes, le `.gmrc` et le schéma
`graphile_migrate` de graphile-migrate. Il n'y a rien à convertir : dans un
projet existant, remplacez `graphile-migrate` par `pgmigrate`.

```bash
pgmigrate status
```

Les commandes et leurs options ont les mêmes noms. `--!include` et la commande
`current`, issus de la préversion 2.0, sont disponibles. Vous pouvez revenir à
graphile-migrate à tout moment ; seule la version 2.0 comprend `--!include`.

Pensez aussi aux commandes lancées par vos actions, si elles appellent
`graphile-migrate`.

Des [tests de conformité](comparaison.md#conformité) comparent les deux outils
commande par commande.

## Différences

- `status` ne demande pas de base shadow, et affiche le nom complet des
  migrations en attente.
- Un espace ou un commentaire modifié dans un texte entre `$$` relance la
  migration, sauf dans le code SQL ou PL/pgSQL d'une fonction ou d'un bloc `do`.
- Un `commit` qui échoue laisse `current.sql` intact, en-têtes compris.
- `--! no-transaction` est reconnu après des en-têtes comme `--! Message:`.
- Une barre oblique inverse en fin de chaîne (`'\'`) est acceptée, alors que
  graphile-migrate refuse le fichier.
- Un commentaire `/*! … */` est ignoré comme les autres.
- Sans `sslmode`, TLS est utilisé si le serveur le propose.
- L'option `logger` et l'utilisation comme bibliothèque Node ne sont pas
  reprises.
