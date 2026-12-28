--! no-transaction
create index concurrently if not exists orders_user_id_idx
  on app.orders (user_id);
