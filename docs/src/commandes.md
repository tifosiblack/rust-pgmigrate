# Commandes

`pgmigrate <commande> --help` décrit toutes les options. `--config` (`-c`) est
accepté partout.

## init

Crée `.gmrc` et `migrations/`. Avec `--folder`, la migration courante est un
dossier.

## watch

Applique les migrations validées, puis la migration courante, et recommence à
chaque modification. `--once` s'arrête après la première exécution, `--shadow`
utilise la base shadow.

## current

Comme `watch --once`. `--forceActions` lance les actions même si rien n'a
changé.

## commit

Recrée la base shadow, y teste toutes les migrations, puis valide la migration
courante et l'applique à la base principale. En cas d'échec, `current.sql` reste
intact.

```bash
pgmigrate commit -m "Add users"
```

## uncommit

Ramène la dernière migration validée dans la migration courante, qui doit être
vide. La base principale oublie la migration mais garde ses tables. Ne l'utilisez
pas si d'autres bases ont déjà appliqué la migration.

## migrate

Applique les migrations validées manquantes, sans la migration courante.
Options : `--shadow` et `--forceActions`.

## status

Indique l'état par son code de sortie :

| Code | Signification |
| --- | --- |
| 0 | Tout est à jour. |
| 1 | Des migrations validées sont en attente, ou une erreur est survenue. |
| 2 | La migration courante n'est pas vide. |
| 3 | Les deux : migrations en attente et migration courante non vide. |

`--skipDatabase` ne vérifie que la migration courante.

## reset

**Supprime la base et toutes ses données**, puis la recrée et rejoue les
migrations validées. `--erase` est obligatoire pour confirmer.

```bash
pgmigrate reset --erase            # base principale
pgmigrate reset --erase --shadow   # base shadow
```

## compile

Affiche un fichier SQL après remplacement des inclusions et des variables. Sans
fichier, lit l'entrée standard.

```bash
echo 'select :DATABASE_NAME' | pgmigrate compile
```

## run

Compile un fichier SQL, puis l'exécute. Utile pour des données de développement.
Si le fichier contient une seule requête, son résultat est affiché.

```bash
pgmigrate run seed.sql
echo 'select count(*) from users' | pgmigrate run
```

| Option | Connexion |
| --- | --- |
| `--shadow` | Base shadow. |
| `--root` | Superutilisateur, sur la base de l'application. |
| `--rootDatabase` | Superutilisateur, sur la base root. |

## completion

Génère l'[autocomplétion](installation.md#autocomplétion) du shell.
