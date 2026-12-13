-- GES-18 · El texto de la última novedad que reportó la transportadora (`novedad_servientrega` de Dropi: «No
-- contesta Cliente», «Dirección errada»). Puede traer texto libre del mensajero con el nombre del cliente: es un
-- dato personal del pedido (nunca en logs ni en la auditoría; se borra con el pedido). Dropi lo deja después de
-- solucionada la novedad: `gestion` lo muestra solo mientras el pedido está en novedad.
ALTER TABLE pedidos.pedido ADD COLUMN novedad text CHECK (length(novedad) <= 300);
