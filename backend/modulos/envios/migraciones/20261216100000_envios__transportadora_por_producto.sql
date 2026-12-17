-- Módulo `envios` · ENV-01 y ENV-02: la transportadora recomendada es por ciudad y por producto (pedido del dueño,
-- 16/12/2026). Cada ciudad conserva la suya (`envios.recomendacion`), que vale para todos los productos menos los que
-- tienen otra en esa ciudad: los de aquí, con su alterna y su nota. La llave garantiza una sola por ciudad y producto.
-- Se editan con su ciudad (la `version` de la recomendación). Los productos no se borran (se desactivan), así que su
-- llave no cae en cascada. Igual a docs/diseno/esquema.sql.

ALTER TABLE envios.recomendacion ADD CONSTRAINT recomendacion_empresa_uk UNIQUE (empresa_id, id);

CREATE TABLE envios.recomendacion_producto (
  empresa_id         bigint NOT NULL REFERENCES empresas.empresa (id),
  recomendacion_id   bigint NOT NULL,
  producto_id        bigint NOT NULL,
  transportadora_id  smallint NOT NULL REFERENCES envios.transportadora (id),
  alterna_id         smallint REFERENCES envios.transportadora (id),
  nota               text CHECK (length(nota) <= 300),
  PRIMARY KEY (empresa_id, recomendacion_id, producto_id),
  CONSTRAINT recomendacion_producto_recomendacion_fk FOREIGN KEY (empresa_id, recomendacion_id)
    REFERENCES envios.recomendacion (empresa_id, id) ON DELETE CASCADE,
  CONSTRAINT recomendacion_producto_producto_fk      FOREIGN KEY (empresa_id, producto_id)
    REFERENCES productos.producto (empresa_id, id),
  CONSTRAINT recomendacion_producto_alterna_ck       CHECK (alterna_id <> transportadora_id)
);
CREATE INDEX recomendacion_producto_producto_idx ON envios.recomendacion_producto (empresa_id, producto_id);

CALL nucleo.aislar_por_empresa('envios.recomendacion_producto');
