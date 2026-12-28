# Déploiement

En production, une seule commande est nécessaire, avant de démarrer la nouvelle
version de l'application :

```bash
DATABASE_URL="postgres://…" pgmigrate migrate
```

Elle applique dans l'ordre les migrations manquantes. Si elle est lancée deux
fois en même temps, la seconde s'arrête avec une erreur au lieu d'interférer.
Chaque migration est appliquée entièrement ou pas du tout, sauf celles marquées
`--! no-transaction`.

Le fichier `.gmrc` et le dossier `migrations/` doivent être présents. Ne lancez
jamais `reset` en production.

## GitHub Actions

```yaml
jobs:
  migrate:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - name: Installer pgmigrate
        run: |
          curl -sSfL https://github.com/tifosiblack/rust-pgmigrate/releases/latest/download/pgmigrate-x86_64-unknown-linux-musl.tar.gz \
            | sudo tar -xz -C /usr/local/bin ./pgmigrate
      - run: pgmigrate migrate
        env:
          DATABASE_URL: ${{ secrets.DATABASE_URL }}
```

## Refuser une migration oubliée

Dans les vérifications d'une pull request, `status` échoue si la migration
courante n'a pas été validée. Aucune base n'est contactée, mais `DATABASE_URL`
doit être définie :

```bash
DATABASE_URL="postgres:///unused" pgmigrate status --skipDatabase
```

## Fins de ligne

Les empreintes supposent des fins de ligne LF. Si une partie de l'équipe est
sous Windows, ajoutez ceci à `.gitattributes` :

```text
migrations/**/*.sql text eol=lf
```

## Travailler à plusieurs

Les migrations validées forment une chaîne : chacune contient l'empreinte de la
précédente. Si deux branches valident chacune une migration, la seconde à
fusionner doit refaire la sienne :

```bash
pgmigrate uncommit
git add migrations && git commit -m "Uncommit migration"
git merge main
pgmigrate migrate
pgmigrate commit
```
