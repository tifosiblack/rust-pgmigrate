create or replace function app.current_user_id() returns bigint
  language sql stable as $$
  select nullif(current_setting('app.user_id', true), '')::bigint
$$;

alter table app.users enable row level security;

drop policy if exists own_account on app.users;

create policy own_account on app.users
  using (id = app.current_user_id());
