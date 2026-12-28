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

## Différences

- `status` ne demande pas de base shadow.
- Un commentaire modifié dans un corps de fonction (`$$ … $$`) relance la
  migration, puisque le code stocké change.
- Un `commit` qui échoue laisse `current.sql` intact, en-têtes compris.
- `--! no-transaction` est reconnu après des en-têtes comme `--! Message:`.
- Sans `sslmode`, TLS est utilisé si le serveur le propose.
- L'option `logger` et l'utilisation comme bibliothèque Node ne sont pas
  reprises.
