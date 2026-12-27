-- Módulo `reportes` · LOG-01 a LOG-08 (fase 13): la logística de los pedidos que ya se borraron (retención de 3 meses),
-- sin datos personales, para que la tabla de logística y su comparación con un mes anterior den lo mismo antes y
-- después del borrado. Los guarda `notiasis borrar-pedidos-viejos` en la misma transacción. Dueño:
-- backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

-- Los pedidos confirmados (ni pendientes ni cancelados) por el día de su creación, tienda, moneda, producto principal
-- (el de más unidades del pedido: su ID en el origen y su nombre), transportadora, departamento, ciudad y grupo de hoy,
-- con cuántos van con y sin recaudo, la suma de sus fletes y de sus ganancias (la de los que la tienen) y, de cada
-- tiempo (hasta confirmar, despachar, entregar y devolver), la suma de segundos y cuántos se midieron.
CREATE TABLE reportes.logistica_borrada (
  empresa_id           bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha                date NOT NULL,
  fuente_id            bigint,
  moneda               text NOT NULL CHECK (moneda ~ '^[A-Z]{3}$'),
  producto_id_externo  bigint,
  nombre_producto      text NOT NULL,
  transportadora       text NOT NULL,
  departamento         text NOT NULL,
  ciudad               text NOT NULL,
  grupo                pedidos.grupo_estado NOT NULL,
  pedidos              integer NOT NULL CHECK (pedidos > 0),
  con_recaudo          integer NOT NULL DEFAULT 0,
  sin_recaudo          integer NOT NULL DEFAULT 0,
  flete                bigint NOT NULL DEFAULT 0,
  ganancia             bigint NOT NULL DEFAULT 0,
  con_ganancia         integer NOT NULL DEFAULT 0,
  segundos_confirmar   bigint NOT NULL DEFAULT 0,
  medidos_confirmar    integer NOT NULL DEFAULT 0,
  segundos_despachar   bigint NOT NULL DEFAULT 0,
  medidos_despachar    integer NOT NULL DEFAULT 0,
  segundos_entregar    bigint NOT NULL DEFAULT 0,
  medidos_entregar     integer NOT NULL DEFAULT 0,
  segundos_devolver    bigint NOT NULL DEFAULT 0,
  medidos_devolver     integer NOT NULL DEFAULT 0,
  CONSTRAINT logistica_borrada_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, fuente_id, moneda, producto_id_externo, nombre_producto, transportadora, departamento, ciudad,
     grupo),
  CONSTRAINT logistica_borrada_fuente_fk FOREIGN KEY (empresa_id, fuente_id)
    REFERENCES pedidos.fuente (empresa_id, id)
);

CALL nucleo.aislar_por_empresa('reportes.logistica_borrada');
