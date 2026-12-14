-- Módulo `notificaciones` · NOT-01: la plantilla sale solo en los pedidos de unos productos del catálogo de la empresa
-- (se eligen varios en una lista), en vez de una parte del nombre escrita a mano (pedido del dueño, 13/12/2026). Sirve
-- para un pedido si alguna de sus líneas es de uno de esos productos (`pedidos.linea.producto_id`); sin productos,
-- para todos. Los productos no se borran (se desactivan), así que la llave no cae en cascada. Igual a
-- docs/diseno/esquema.sql.

CREATE TABLE notificaciones.plantilla_producto (
  empresa_id    bigint NOT NULL REFERENCES empresas.empresa (id),
  plantilla_id  bigint NOT NULL,
  producto_id   bigint NOT NULL,
  PRIMARY KEY (empresa_id, plantilla_id, producto_id),
  CONSTRAINT plantilla_producto_plantilla_fk FOREIGN KEY (empresa_id, plantilla_id)
    REFERENCES notificaciones.plantilla (empresa_id, id) ON DELETE CASCADE,
  CONSTRAINT plantilla_producto_producto_fk  FOREIGN KEY (empresa_id, producto_id)
    REFERENCES productos.producto (empresa_id, id)
);
CREATE INDEX plantilla_producto_producto_idx ON notificaciones.plantilla_producto (empresa_id, producto_id);

CALL nucleo.aislar_por_empresa('notificaciones.plantilla_producto');

-- Lo escrito pasa a los productos de la empresa cuyo nombre lo contiene (sin tildes ni mayúsculas), como se comparaba
-- con las líneas de los pedidos. Una plantilla cuyo texto no es de ningún producto del catálogo se desactiva: sin
-- productos saldría en todos los pedidos.
INSERT INTO notificaciones.plantilla_producto (empresa_id, plantilla_id, producto_id)
SELECT p.empresa_id, p.id, pr.id
FROM notificaciones.plantilla p
JOIN productos.producto pr
  ON pr.empresa_id = p.empresa_id
 AND strpos(nucleo.normalizar(pr.nombre), nucleo.normalizar(p.filtro_producto)) > 0
WHERE nucleo.normalizar(coalesce(p.filtro_producto, '')) <> '';

UPDATE notificaciones.plantilla p
SET activa = false, version = version + 1
WHERE nucleo.normalizar(coalesce(p.filtro_producto, '')) <> ''
  AND NOT EXISTS (SELECT 1 FROM notificaciones.plantilla_producto pp
                  WHERE pp.empresa_id = p.empresa_id AND pp.plantilla_id = p.id);

ALTER TABLE notificaciones.plantilla DROP COLUMN filtro_producto;
