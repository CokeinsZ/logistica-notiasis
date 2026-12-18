-- Módulo `reportes` · la tienda de trabajo (17/12/2026): los totales de lo que se borra se guardan también por tienda
-- (la fuente del pedido: una cuenta de Dropi), para que el tablero y el desempeño de una tienda den lo mismo antes y
-- después del borrado. Lo que se guardó antes no tiene tienda (NULL): cuenta en «Todas las tiendas» y en ninguna
-- tienda. Dueño: backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

ALTER TABLE reportes.pedidos_borrados ADD COLUMN fuente_id bigint;
ALTER TABLE reportes.pedidos_borrados DROP CONSTRAINT pedidos_borrados_uk;
ALTER TABLE reportes.pedidos_borrados
  ADD CONSTRAINT pedidos_borrados_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, fuente_id, grupo, estado, transportadora, departamento, ciudad, municipio_id, moneda),
  ADD CONSTRAINT pedidos_borrados_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);

ALTER TABLE reportes.productos_borrados ADD COLUMN fuente_id bigint;
ALTER TABLE reportes.productos_borrados DROP CONSTRAINT productos_borrados_uk;
ALTER TABLE reportes.productos_borrados
  ADD CONSTRAINT productos_borrados_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, fuente_id, grupo, producto_id, producto_id_externo, nombre_producto),
  ADD CONSTRAINT productos_borrados_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);

ALTER TABLE reportes.resultados_borrados ADD COLUMN fuente_id bigint;
ALTER TABLE reportes.resultados_borrados DROP CONSTRAINT resultados_borrados_uk;
ALTER TABLE reportes.resultados_borrados
  ADD CONSTRAINT resultados_borrados_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, fuente_id, usuario_id, resultado, franja),
  ADD CONSTRAINT resultados_borrados_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);

ALTER TABLE reportes.sin_marcar_borrados ADD COLUMN fuente_id bigint;
ALTER TABLE reportes.sin_marcar_borrados DROP CONSTRAINT sin_marcar_borrados_pkey;
ALTER TABLE reportes.sin_marcar_borrados
  ADD CONSTRAINT sin_marcar_borrados_uk UNIQUE NULLS NOT DISTINCT (empresa_id, fecha, fuente_id),
  ADD CONSTRAINT sin_marcar_borrados_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);

ALTER TABLE reportes.cancelaciones_borradas ADD COLUMN fuente_id bigint;
ALTER TABLE reportes.cancelaciones_borradas DROP CONSTRAINT cancelaciones_borradas_uk;
ALTER TABLE reportes.cancelaciones_borradas
  ADD CONSTRAINT cancelaciones_borradas_uk UNIQUE NULLS NOT DISTINCT (empresa_id, fecha, fuente_id, motivo),
  ADD CONSTRAINT cancelaciones_borradas_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);

ALTER TABLE reportes.cancelaciones_por_producto_borradas ADD COLUMN fuente_id bigint;
ALTER TABLE reportes.cancelaciones_por_producto_borradas DROP CONSTRAINT cancelaciones_por_producto_borradas_uk;
ALTER TABLE reportes.cancelaciones_por_producto_borradas
  ADD CONSTRAINT cancelaciones_por_producto_borradas_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, fuente_id, motivo, producto_id_externo, nombre_producto),
  ADD CONSTRAINT cancelaciones_por_producto_borradas_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);

ALTER TABLE reportes.efectividad_borrada ADD COLUMN fuente_id bigint;
ALTER TABLE reportes.efectividad_borrada DROP CONSTRAINT efectividad_borrada_uk;
ALTER TABLE reportes.efectividad_borrada
  ADD CONSTRAINT efectividad_borrada_uk UNIQUE NULLS NOT DISTINCT (empresa_id, fecha, fuente_id, usuario_id, grupo),
  ADD CONSTRAINT efectividad_borrada_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id);
