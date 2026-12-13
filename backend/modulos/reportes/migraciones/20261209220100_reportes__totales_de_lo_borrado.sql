-- Módulo `reportes` · los totales de los pedidos que ya se borraron (retención de 3 meses, docs/politica-de-datos.md),
-- sin datos personales. Los guarda `vj borrar-pedidos-viejos` en la misma transacción en que borra, y los reportes
-- los suman a lo que sale de las vistas publicadas: el tablero y el desempeño de esos días dan los mismos números
-- que antes del borrado. Cada borrado suma a lo que ya había (los días del desempeño pueden repetirse entre un mes y
-- el siguiente; los pedidos, no). Dueño: backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

CREATE SCHEMA reportes;

-- REP-01 a REP-04 · Los pedidos borrados (sin los retirados), por día de creación y por todo lo que agrupa el tablero.
-- `total`: la suma de sus valores, en la unidad menor de `moneda`.
CREATE TABLE reportes.pedidos_borrados (
  empresa_id      bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha           date NOT NULL,
  grupo           pedidos.grupo_estado NOT NULL,
  estado          text NOT NULL CHECK (length(estado) <= 120),
  transportadora  text NOT NULL CHECK (length(transportadora) <= 80),
  departamento    text NOT NULL CHECK (length(departamento) <= 80),
  ciudad          text NOT NULL CHECK (length(ciudad) <= 120),
  municipio_id    integer REFERENCES envios.municipio (id),
  moneda          text NOT NULL CHECK (moneda ~ '^[A-Z]{3}$'),
  pedidos         integer NOT NULL CHECK (pedidos > 0),
  total           bigint NOT NULL CHECK (total >= 0),
  CONSTRAINT pedidos_borrados_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, grupo, estado, transportadora, departamento, ciudad, municipio_id, moneda)
);

-- Las unidades de cada producto de los pedidos borrados (sin los retirados), por día de creación y grupo del pedido:
-- las estadísticas por producto que promete la política. `pedidos`: cuántos pedidos lo llevaban.
CREATE TABLE reportes.productos_borrados (
  empresa_id           bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha                date NOT NULL,
  grupo                pedidos.grupo_estado NOT NULL,
  producto_id          bigint,
  producto_id_externo  bigint,
  nombre_producto      text NOT NULL CHECK (length(nombre_producto) <= 300),
  pedidos              integer NOT NULL CHECK (pedidos > 0),
  unidades             bigint NOT NULL CHECK (unidades >= 0),
  CONSTRAINT productos_borrados_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, grupo, producto_id, producto_id_externo, nombre_producto),
  CONSTRAINT productos_borrados_producto_fk FOREIGN KEY (empresa_id, producto_id)
    REFERENCES productos.producto (empresa_id, id)
);

-- REP-05 · El resultado que ganó en cada pedido borrado, por día de la gestión (`fecha`), persona (NULL: el equipo,
-- donde un pedido trabajado por dos personas cuenta una vez), resultado y franja (0: antes de las 12:00; 1: de 12:00
-- a 18:00; 2: desde las 18:00). Como `gestion.v_resultado_diario` y `v_resultado_diario_equipo`.
CREATE TABLE reportes.resultados_borrados (
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha       date NOT NULL,
  usuario_id  bigint,
  resultado   text NOT NULL CHECK (resultado IN ('gestionado', 'confirmado', 'cancelado')),
  franja      smallint NOT NULL CHECK (franja BETWEEN 0 AND 2),
  pedidos     integer NOT NULL CHECK (pedidos > 0),
  CONSTRAINT resultados_borrados_uk UNIQUE NULLS NOT DISTINCT (empresa_id, fecha, usuario_id, resultado, franja),
  CONSTRAINT resultados_borrados_persona_fk FOREIGN KEY (empresa_id, usuario_id)
    REFERENCES empresas.miembro (empresa_id, usuario_id)
);

-- REP-05 · Las salidas de pendiente de los pedidos borrados que nadie marcó, por día (`gestion.v_atribucion`).
CREATE TABLE reportes.sin_marcar_borrados (
  empresa_id   bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha        date NOT NULL,
  confirmados  integer NOT NULL CHECK (confirmados >= 0),
  cancelados   integer NOT NULL CHECK (cancelados >= 0),
  PRIMARY KEY (empresa_id, fecha)
);

CALL nucleo.aislar_por_empresa('reportes.pedidos_borrados');
CALL nucleo.aislar_por_empresa('reportes.productos_borrados');
CALL nucleo.aislar_por_empresa('reportes.resultados_borrados');
CALL nucleo.aislar_por_empresa('reportes.sin_marcar_borrados');
