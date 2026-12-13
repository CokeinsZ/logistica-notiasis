-- Módulo `gestion` · el trabajo diario sobre los pedidos (GES-01 a GES-13, GES-17, GES-20 y CFG-03):
-- gestiones (avisos, programados y marcas de confirmado o cancelado), notas con etiquetas, la atribución de cada
-- salida de pendiente y los anticipos recibidos con su comprobante. Dueño: backend/modulos/gestion. Igual a
-- docs/diseno/esquema.sql; las asignaciones (GES-15, GES-16) llegan en la fase 8 y los motivos (CFG-04) se
-- crean ya, pero se editan desde la fase 8.
--
-- El día y la hora de cada gestión (`fecha_operacion`, `hora_operacion`) los escribe la aplicación con la zona
-- horaria de la empresa (`configuracion.ajustes.zona_horaria`, ADR 0014): no son columnas generadas con una
-- zona fija.

CREATE SCHEMA gestion;

CREATE TYPE gestion.proceso AS ENUM ('confirmacion', 'novedad', 'oficina');
CREATE TYPE gestion.resultado AS ENUM (
  'aviso_1', 'aviso_2', 'programado', 'confirmado', 'cancelado',
  'contactado', 'sin_respuesta', 'solucionado', 'devolucion_pedida'
);
CREATE TYPE gestion.medio_pago AS ENUM ('nequi', 'daviplata', 'bancolombia', 'transferencia', 'efectivo', 'otro');

CREATE TABLE gestion.motivo (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  proceso     gestion.proceso NOT NULL,
  nombre      text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 60),
  activo      boolean NOT NULL DEFAULT true,
  orden       smallint NOT NULL DEFAULT 0,
  CONSTRAINT motivo_proceso_uk UNIQUE (empresa_id, id, proceso)
);
CREATE UNIQUE INDEX motivo_nombre_uk ON gestion.motivo (empresa_id, proceso, nucleo.normalizar(nombre));

-- Botones rápidos de las notas (CFG-03). `version`: concurrencia optimista.
CREATE TABLE gestion.etiqueta (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  nombre      text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 1 AND 40),
  activa      boolean NOT NULL DEFAULT true,
  orden       smallint NOT NULL DEFAULT 0,
  version     integer NOT NULL DEFAULT 1,
  CONSTRAINT etiqueta_empresa_uk UNIQUE (empresa_id, id)
);
CREATE UNIQUE INDEX etiqueta_nombre_uk ON gestion.etiqueta (empresa_id, nucleo.normalizar(nombre));

CREATE TABLE gestion.gestion (
  id                  bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id          bigint NOT NULL,
  pedido_id           bigint NOT NULL,
  proceso             gestion.proceso NOT NULL DEFAULT 'confirmacion',
  resultado           gestion.resultado NOT NULL,
  usuario_id          bigint NOT NULL,
  registrada_en       timestamptz NOT NULL DEFAULT now(),
  fecha_operacion     date NOT NULL,
  hora_operacion      time NOT NULL,
  programada_para     date,
  esperando_anticipo  boolean NOT NULL DEFAULT false,
  motivo_id           bigint,
  nota                text CHECK (length(nota) <= 1000),
  anulada_en          timestamptz,
  anulada_por         bigint,
  CONSTRAINT gestion_empresa_uk      UNIQUE (empresa_id, id),
  CONSTRAINT gestion_pedido_fk       FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos.pedido (empresa_id, id),
  CONSTRAINT gestion_autor_fk        FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT gestion_anulador_fk     FOREIGN KEY (empresa_id, anulada_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT gestion_motivo_fk       FOREIGN KEY (empresa_id, motivo_id, proceso) REFERENCES gestion.motivo (empresa_id, id, proceso),
  CONSTRAINT gestion_resultado_ck CHECK (
    CASE proceso
      WHEN 'confirmacion' THEN resultado IN ('aviso_1', 'aviso_2', 'programado', 'confirmado', 'cancelado')
      WHEN 'novedad'      THEN resultado IN ('contactado', 'sin_respuesta', 'programado', 'solucionado', 'devolucion_pedida')
      WHEN 'oficina'      THEN resultado IN ('aviso_1', 'aviso_2', 'contactado', 'sin_respuesta', 'devolucion_pedida')
    END),
  CONSTRAINT gestion_programada_ck   CHECK ((resultado = 'programado') = (programada_para IS NOT NULL)),
  CONSTRAINT gestion_futura_ck       CHECK (programada_para > fecha_operacion),
  CONSTRAINT gestion_anticipo_ck     CHECK (NOT (esperando_anticipo AND resultado IN ('confirmado', 'cancelado'))),
  CONSTRAINT gestion_motivo_ck       CHECK (motivo_id IS NULL OR resultado IN ('cancelado', 'devolucion_pedida')),
  CONSTRAINT gestion_anulacion_ck    CHECK ((anulada_en IS NULL) = (anulada_por IS NULL))
);
CREATE INDEX gestion_pedido_idx      ON gestion.gestion (pedido_id, registrada_en) WHERE anulada_en IS NULL;
CREATE INDEX gestion_fecha_idx       ON gestion.gestion (empresa_id, fecha_operacion, usuario_id) WHERE anulada_en IS NULL;
CREATE INDEX gestion_programada_idx  ON gestion.gestion (empresa_id, programada_para) WHERE programada_para IS NOT NULL AND anulada_en IS NULL;

-- Bitácora del pedido (GES-10). `estado_externo_id`: el estado que tenía en Dropi cuando se escribió.
CREATE TABLE gestion.nota (
  id                 bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id         bigint NOT NULL,
  pedido_id          bigint NOT NULL,
  usuario_id         bigint NOT NULL,
  texto              text CHECK (length(texto) <= 1000),
  estado_externo_id  bigint,
  creada_en          timestamptz NOT NULL DEFAULT now(),
  borrada_en         timestamptz,
  borrada_por        bigint,
  CONSTRAINT nota_empresa_uk  UNIQUE (empresa_id, id),
  CONSTRAINT nota_pedido_fk   FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos.pedido (empresa_id, id),
  CONSTRAINT nota_autor_fk    FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT nota_borrador_fk FOREIGN KEY (empresa_id, borrada_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT nota_estado_fk   FOREIGN KEY (empresa_id, estado_externo_id) REFERENCES pedidos.estado_externo (empresa_id, id),
  CONSTRAINT nota_borrado_ck  CHECK ((borrada_en IS NULL) = (borrada_por IS NULL))
);
CREATE INDEX nota_pedido_idx ON gestion.nota (pedido_id, creada_en) WHERE borrada_en IS NULL;

CREATE TABLE gestion.nota_etiqueta (
  empresa_id   bigint NOT NULL,
  nota_id      bigint NOT NULL,
  etiqueta_id  bigint NOT NULL,
  PRIMARY KEY (nota_id, etiqueta_id),
  CONSTRAINT nota_etiqueta_nota_fk      FOREIGN KEY (empresa_id, nota_id) REFERENCES gestion.nota (empresa_id, id) ON DELETE CASCADE,
  CONSTRAINT nota_etiqueta_etiqueta_fk  FOREIGN KEY (empresa_id, etiqueta_id) REFERENCES gestion.etiqueta (empresa_id, id)
);
-- Para saber si una etiqueta ya se usó (no se borra: se desactiva).
CREATE INDEX nota_etiqueta_etiqueta_idx ON gestion.nota_etiqueta (etiqueta_id);

-- Una nota necesita texto o al menos una etiqueta. Se revisa al confirmar la transacción: las etiquetas se
-- guardan después de la nota.
CREATE FUNCTION gestion.verificar_nota_no_vacia() RETURNS trigger
  LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.borrada_en IS NULL AND coalesce(btrim(NEW.texto), '') = ''
     AND NOT EXISTS (SELECT 1 FROM gestion.nota_etiqueta ne WHERE ne.nota_id = NEW.id) THEN
    RAISE EXCEPTION 'la nota % no tiene texto ni etiquetas', NEW.id USING ERRCODE = 'check_violation';
  END IF;
  RETURN NULL;
END $$;

CREATE CONSTRAINT TRIGGER nota_no_vacia AFTER INSERT ON gestion.nota
  DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION gestion.verificar_nota_no_vacia();

-- GES-08 · Cada salida de pendiente (una fila del historial de estados) atribuida a quien la marcó, o «sin
-- marcar» (sin persona). `resultado`: lo que hizo Dropi (cancelado o cualquier otro grupo, confirmado).
-- `fecha_operacion`: el día de la empresa en que ocurrió.
CREATE TABLE gestion.atribucion (
  historial_estado_id  bigint PRIMARY KEY,
  empresa_id           bigint NOT NULL,
  pedido_id            bigint NOT NULL,
  resultado            gestion.resultado NOT NULL CHECK (resultado IN ('confirmado', 'cancelado')),
  usuario_id           bigint,
  gestion_id           bigint,
  ocurrido_en          timestamptz NOT NULL,
  fecha_operacion      date NOT NULL,
  creado_en            timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT atribucion_historial_fk  FOREIGN KEY (empresa_id, historial_estado_id) REFERENCES pedidos.historial_estado (empresa_id, id),
  CONSTRAINT atribucion_pedido_fk     FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos.pedido (empresa_id, id),
  CONSTRAINT atribucion_persona_fk    FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT atribucion_gestion_fk    FOREIGN KEY (empresa_id, gestion_id) REFERENCES gestion.gestion (empresa_id, id),
  CONSTRAINT atribucion_marca_ck      CHECK ((usuario_id IS NULL) = (gestion_id IS NULL))
);
CREATE INDEX atribucion_fecha_idx    ON gestion.atribucion (empresa_id, fecha_operacion, usuario_id);
CREATE INDEX atribucion_pedido_idx   ON gestion.atribucion (pedido_id, ocurrido_en);
CREATE INDEX atribucion_gestion_idx  ON gestion.atribucion (gestion_id) WHERE gestion_id IS NOT NULL;

-- GES-17 · Anticipos recibidos, con su comprobante (imagen o PDF). Uno vigente por pedido.
CREATE TABLE gestion.anticipo (
  id               bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id       bigint NOT NULL,
  pedido_id        bigint NOT NULL,
  monto            nucleo.dinero NOT NULL CHECK (monto > 0),
  medio            gestion.medio_pago NOT NULL,
  referencia       text CHECK (length(referencia) <= 80),
  comprobante_id   bigint,
  registrado_por   bigint NOT NULL,
  registrado_en    timestamptz NOT NULL DEFAULT now(),
  anulado_por      bigint,
  anulado_en       timestamptz,
  CONSTRAINT anticipo_pedido_fk       FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos.pedido (empresa_id, id),
  CONSTRAINT anticipo_comprobante_fk  FOREIGN KEY (empresa_id, comprobante_id) REFERENCES archivos.archivo (empresa_id, id),
  CONSTRAINT anticipo_autor_fk        FOREIGN KEY (empresa_id, registrado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT anticipo_anulador_fk     FOREIGN KEY (empresa_id, anulado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT anticipo_anulacion_ck    CHECK ((anulado_por IS NULL) = (anulado_en IS NULL))
);
CREATE UNIQUE INDEX anticipo_vigente_uk ON gestion.anticipo (pedido_id) WHERE anulado_en IS NULL;

CALL nucleo.aislar_por_empresa('gestion.motivo');
CALL nucleo.aislar_por_empresa('gestion.etiqueta');
CALL nucleo.aislar_por_empresa('gestion.gestion');
CALL nucleo.aislar_por_empresa('gestion.nota');
CALL nucleo.aislar_por_empresa('gestion.nota_etiqueta');
CALL nucleo.aislar_por_empresa('gestion.atribucion');
CALL nucleo.aislar_por_empresa('gestion.anticipo');

-- Un resultado por pedido y por día (GES-02): confirmado > cancelado > gestionado. La hora del que gana
-- decide la franja. Por persona y para el equipo (un pedido trabajado por dos personas cuenta una vez).
CREATE VIEW gestion.v_resultado_diario WITH (security_invoker = true) AS
SELECT DISTINCT ON (g.empresa_id, g.fecha_operacion, g.usuario_id, g.pedido_id)
       g.empresa_id, g.fecha_operacion, g.usuario_id, g.pedido_id,
       CASE g.resultado WHEN 'confirmado' THEN 'confirmado' WHEN 'cancelado' THEN 'cancelado' ELSE 'gestionado' END AS resultado,
       g.hora_operacion
FROM gestion.gestion g
WHERE g.anulada_en IS NULL AND g.proceso = 'confirmacion'
ORDER BY g.empresa_id, g.fecha_operacion, g.usuario_id, g.pedido_id,
         CASE g.resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END DESC,
         g.registrada_en DESC;

CREATE VIEW gestion.v_resultado_diario_equipo WITH (security_invoker = true) AS
SELECT DISTINCT ON (g.empresa_id, g.fecha_operacion, g.pedido_id)
       g.empresa_id, g.fecha_operacion, g.pedido_id,
       CASE g.resultado WHEN 'confirmado' THEN 'confirmado' WHEN 'cancelado' THEN 'cancelado' ELSE 'gestionado' END AS resultado,
       g.hora_operacion
FROM gestion.gestion g
WHERE g.anulada_en IS NULL AND g.proceso = 'confirmacion'
ORDER BY g.empresa_id, g.fecha_operacion, g.pedido_id,
         CASE g.resultado WHEN 'confirmado' THEN 3 WHEN 'cancelado' THEN 2 ELSE 1 END DESC,
         g.registrada_en DESC;
