--! no-transaction
alter type app.order_status add value if not exists 'shipped' after 'paid';
