create or replace function app.touch_updated_at() returns trigger
  language plpgsql as $$
begin
  new.updated_at := now();
  return new;
end;
$$;

drop trigger if exists touch_updated_at on app.users;

create trigger touch_updated_at
  before update on app.users
  for each row execute function app.touch_updated_at();
