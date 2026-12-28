create table if not exists app.countries (
  code text primary key,
  name text not null
);

insert into app.countries (code, name) values
  ('FR', 'France'),
  ('BE', 'Belgique')
on conflict (code) do update set name = excluded.name;
