create schema if not exists app;

drop table if exists app.users cascade;

create table app.users (
  id bigint generated always as identity primary key,
  email text not null unique check (email like '%_@_%'),
  created_at timestamptz not null default now(),
  updated_at timestamptz not null default now()
);

comment on table app.users is 'Un compte utilisateur.';
