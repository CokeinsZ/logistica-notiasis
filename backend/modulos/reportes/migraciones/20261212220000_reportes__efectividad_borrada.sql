-- Módulo `reportes` · REP-06 (fase 8): la efectividad real de los pedidos que ya se borraron (retención de 3 meses),
-- sin datos personales, para que la efectividad de esos días dé lo mismo que antes del borrado (como
-- `reportes.resultados_borrados` con el desempeño). Los guarda `vj borrar-pedidos-viejos` en la misma transacción.
-- Dueño: backend/modulos/reportes. Iguales a docs/diseno/esquema.sql.

-- Los pedidos confirmados, por el día de su última salida confirmada de pendiente (`gestion.v_atribucion`), quien la
-- marcó (NULL: nadie) y el grupo en que quedaron (sin los retirados).
CREATE TABLE reportes.efectividad_borrada (
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  fecha       date NOT NULL,
  usuario_id  bigint,
  grupo       pedidos.grupo_estado NOT NULL,
  pedidos     integer NOT NULL CHECK (pedidos > 0),
  CONSTRAINT efectividad_borrada_uk UNIQUE NULLS NOT DISTINCT (empresa_id, fecha, usuario_id, grupo),
  CONSTRAINT efectividad_borrada_persona_fk FOREIGN KEY (empresa_id, usuario_id)
    REFERENCES empresas.miembro (empresa_id, usuario_id)
);

CALL nucleo.aislar_por_empresa('reportes.efectividad_borrada');
