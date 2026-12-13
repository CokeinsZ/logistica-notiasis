-- Módulo `pedidos` · retención de 3 meses (docs/politica-de-datos.md): hasta qué día de creación (`fecha_creacion`)
-- se borraron los pedidos de cada empresa. Lo anota `vj borrar-pedidos-viejos`; la sincronización ya no registra
-- pedidos de esos días (un pedido viejo que cambia de estado en Dropi no vuelve con los datos de su cliente).
-- Igual a docs/diseno/esquema.sql.

CREATE TABLE pedidos.retencion (
  empresa_id      bigint PRIMARY KEY REFERENCES empresas.empresa (id),
  borrados_hasta  date NOT NULL,
  borrado_en      timestamptz NOT NULL DEFAULT now()
);

CALL nucleo.aislar_por_empresa('pedidos.retencion');
