-- Módulo `empresas` · EMP-21: pausas activas (pedido del dueño, 17/12/2026). Un administrador programa a quienes
-- confirman una pausa con fecha, hora y duración (hasta 4 horas). Mientras dura, esa persona no trabaja en la empresa:
-- la API le responde 403 `pausa_activa` y la app le muestra la pantalla de pausa. Una fila por persona; dos pausas de
-- la misma persona en la empresa no se cruzan. Cada persona ve sus propias pausas en todas sus empresas (para avisarle
-- antes de que empiece), como ya ve sus permisos. Igual a docs/diseno/esquema.sql.

CREATE TABLE empresas.pausa (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  usuario_id  bigint NOT NULL,
  inicio      timestamptz NOT NULL,
  fin         timestamptz NOT NULL,
  creada_por  bigint NOT NULL,
  creada_en   timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT pausa_miembro_fk   FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id) ON DELETE CASCADE,
  CONSTRAINT pausa_autor_fk     FOREIGN KEY (empresa_id, creada_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT pausa_duracion_ck  CHECK (fin > inicio AND fin - inicio <= interval '4 hours'),
  CONSTRAINT pausa_sin_cruce_ex EXCLUDE USING gist (empresa_id WITH =, usuario_id WITH =, tstzrange(inicio, fin) WITH &&)
);
CREATE INDEX pausa_usuario_idx ON empresas.pausa (usuario_id, fin);

CALL nucleo.aislar_por_empresa('empresas.pausa');
CREATE POLICY propias ON empresas.pausa FOR SELECT
  USING (usuario_id = (SELECT nucleo.usuario_actual()));
