-- ADR 0014, punto 8 · Los productos son de un país de Dropi: sus precios van en la moneda de allá y sus IDs son
-- del catálogo de Dropi de ese país (el mismo número puede ser otro producto en otro país). Los que hay quedan en
-- Colombia. Un pedido solo se relaciona con los productos del país de su cuenta.
ALTER TABLE productos.producto
  ADD COLUMN pais text NOT NULL DEFAULT 'CO' CONSTRAINT producto_pais_ck CHECK (pais ~ '^[A-Z]{2}$');
ALTER TABLE productos.producto ALTER COLUMN pais DROP DEFAULT;
DROP INDEX productos.producto_nombre_uk;
CREATE UNIQUE INDEX producto_nombre_uk ON productos.producto (empresa_id, pais, nucleo.normalizar(nombre));

ALTER TABLE productos.id_externo
  ADD COLUMN pais text NOT NULL DEFAULT 'CO' CONSTRAINT id_externo_pais_ck CHECK (pais ~ '^[A-Z]{2}$');
ALTER TABLE productos.id_externo ALTER COLUMN pais DROP DEFAULT;
ALTER TABLE productos.id_externo DROP CONSTRAINT id_externo_pkey;
ALTER TABLE productos.id_externo ADD PRIMARY KEY (empresa_id, pais, id_externo);
