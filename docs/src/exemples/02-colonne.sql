alter table app.users
  add column if not exists locale text not null default 'fr';

-- Une contrainte n'a pas de « if not exists » : on la supprime d'abord.
alter table app.users
  drop constraint if exists users_locale_check;
alter table app.users
  add constraint users_locale_check check (locale in ('fr', 'en'));
