-- Módulo `reportes` · el dinero de lo que se borra (fase 11, DIN-04 a DIN-07, 18/12/2026): para que el tablero, el
-- desempeño y la calculadora den lo mismo antes y después del borrado mensual, los totales guardan también el dinero de
-- esos pedidos, en la unidad menor de su moneda. Lo guardado antes no lo tiene (NULL): cuenta en los conteos, no en el
-- dinero. Dueño: backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

-- DIN-04 y DIN-05 · Por día, grupo, estado, transportadora, ciudad y moneda: la suma de los costos de los pedidos que lo
-- tenían y cuántos eran; la de sus ganancias (la exacta o, sin ella, la estimada) y cuántos la tenían; y cuántos con
-- la exacta.
ALTER TABLE reportes.pedidos_borrados
  ADD COLUMN costo        bigint CHECK (costo >= 0),
  ADD COLUMN con_costo    integer CHECK (con_costo >= 0),
  ADD COLUMN ganancia     bigint,
  ADD COLUMN con_ganancia integer CHECK (con_ganancia >= 0),
  ADD COLUMN exactas      integer CHECK (exactas >= 0);

-- DIN-07 · Por producto: su moneda y su parte del dinero de los pedidos que lo llevaban (un pedido con varios productos
-- se reparte entre ellos según su costo o, sin costos, sus unidades).
ALTER TABLE reportes.productos_borrados
  ADD COLUMN moneda       text CHECK (moneda ~ '^[A-Z]{3}$'),
  ADD COLUMN valor        bigint CHECK (valor >= 0),
  ADD COLUMN flete        bigint CHECK (flete >= 0),
  ADD COLUMN costo        bigint CHECK (costo >= 0),
  ADD COLUMN con_costo    integer CHECK (con_costo >= 0),
  ADD COLUMN ganancia     bigint,
  ADD COLUMN con_ganancia integer CHECK (con_ganancia >= 0),
  ADD COLUMN exactas      integer CHECK (exactas >= 0);

-- DIN-06 · El valor de los cancelados de cada motivo (sin los retirados), en su moneda.
ALTER TABLE reportes.cancelaciones_borradas
  ADD COLUMN moneda text CHECK (moneda ~ '^[A-Z]{3}$'),
  ADD COLUMN valor  bigint CHECK (valor >= 0);
