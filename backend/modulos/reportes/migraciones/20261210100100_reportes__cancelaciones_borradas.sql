-- Módulo `reportes` · REP-07 (fase 8): los motivos de cancelación de los pedidos que ya se borraron (retención de 3
-- meses), sin datos personales, para que el reporte de esos días dé lo mismo que antes del borrado (como
-- `reportes.resultados_borrados` con el desempeño). Los guarda `vj borrar-pedidos-viejos` en la misma transacción.
-- El motivo va por su nombre (NULL: sin motivo): el motivo puede borrarse después, cuando ya nadie lo usa.
-- Dueño: backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

-- Los pedidos que el equipo canceló cada día (el resultado que ganó ese día, como en el desempeño), por motivo.
CREATE TABLE reportes.cancelaciones_borradas (
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha       date NOT NULL,
  motivo      text CHECK (length(motivo) <= 60),
  pedidos     integer NOT NULL CHECK (pedidos > 0),
  CONSTRAINT cancelaciones_borradas_uk UNIQUE NULLS NOT DISTINCT (empresa_id, fecha, motivo)
);

-- Los mismos, por cada producto que llevaban (un pedido con dos productos cuenta en los dos; sin los retirados).
CREATE TABLE reportes.cancelaciones_por_producto_borradas (
  empresa_id           bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha                date NOT NULL,
  motivo               text CHECK (length(motivo) <= 60),
  producto_id_externo  bigint,
  nombre_producto      text NOT NULL CHECK (length(nombre_producto) <= 300),
  pedidos              integer NOT NULL CHECK (pedidos > 0),
  CONSTRAINT cancelaciones_por_producto_borradas_uk UNIQUE NULLS NOT DISTINCT
    (empresa_id, fecha, motivo, producto_id_externo, nombre_producto)
);

CALL nucleo.aislar_por_empresa('reportes.cancelaciones_borradas');
CALL nucleo.aislar_por_empresa('reportes.cancelaciones_por_producto_borradas');
