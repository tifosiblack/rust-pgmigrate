drop table if exists app.orders;
drop type if exists app.order_status;

create type app.order_status as enum ('draft', 'paid');

create table app.orders (
  id bigint generated always as identity primary key,
  user_id bigint not null references app.users,
  status app.order_status not null default 'draft'
);
