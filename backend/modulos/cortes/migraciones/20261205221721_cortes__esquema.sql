-- Módulo `cortes` · horas programadas de cada empresa y fotos de sus números (COR-01 a COR-03, CFG-02).
-- Dueño: backend/modulos/cortes. Solo este módulo escribe en el esquema `cortes`; los números los lee de las
-- vistas publicadas de `pedidos` y `gestion` (sin datos personales). Igual a docs/diseno/esquema.sql.
--
-- Un corte es una foto: no se recalcula. `fecha` y `hora_programada` están en la zona horaria de la empresa
-- (`configuracion.ajustes.zona_horaria`); `tomado_en`, el instante real. Un corte manual no tiene hora programada
-- y sí quién lo tomó. Los de gestión traen además una fila por persona, una «Sin marcar» y una «Equipo».

CREATE SCHEMA cortes;

CREATE TYPE cortes.tipo AS ENUM ('gestion', 'plataforma');
CREATE TYPE cortes.fila AS ENUM ('persona', 'sin_marcar', 'equipo');

CREATE TABLE cortes.hora_programada (
  id          bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id  bigint NOT NULL REFERENCES empresas.empresa (id),
  tipo        cortes.tipo NOT NULL,
  hora        time(0) NOT NULL,
  activa      boolean NOT NULL DEFAULT true,
  CONSTRAINT hora_programada_uk UNIQUE (empresa_id, tipo, hora)
);

CREATE TABLE cortes.corte (
  id                      bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id              bigint NOT NULL REFERENCES empresas.empresa (id),
  tipo                    cortes.tipo NOT NULL,
  fecha                   date NOT NULL,
  hora_programada         time(0),
  tomado_en               timestamptz NOT NULL DEFAULT now(),
  tomado_por              bigint,
  pendientes              nucleo.conteo NOT NULL,
  verde                   nucleo.conteo NOT NULL,
  amarillo                nucleo.conteo NOT NULL,
  naranja                 nucleo.conteo NOT NULL,
  rojo                    nucleo.conteo NOT NULL,
  creados_dia             nucleo.conteo NOT NULL,
  confirmados_de_creados  nucleo.conteo NOT NULL,
  cancelados_de_creados   nucleo.conteo NOT NULL,
  por_despachar           nucleo.conteo NOT NULL,
  en_camino               nucleo.conteo NOT NULL,
  en_oficina              nucleo.conteo NOT NULL,
  novedad                 nucleo.conteo NOT NULL,
  entregados_dia          nucleo.conteo NOT NULL,
  devoluciones_dia        nucleo.conteo NOT NULL,
  confirmados_dia         nucleo.conteo NOT NULL,
  cancelados_dia          nucleo.conteo NOT NULL,
  CONSTRAINT corte_programado_uk UNIQUE (empresa_id, tipo, fecha, hora_programada),
  CONSTRAINT corte_tipo_uk       UNIQUE (empresa_id, id, tipo),
  CONSTRAINT corte_autor_fk      FOREIGN KEY (empresa_id, tomado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT corte_origen_ck     CHECK ((hora_programada IS NULL) = (tomado_por IS NOT NULL)),
  CONSTRAINT corte_semaforo_ck   CHECK (verde + amarillo + naranja + rojo = pendientes)
);
CREATE INDEX corte_fecha_idx ON cortes.corte (empresa_id, fecha, tipo);

-- Una fila por persona (o «Sin marcar», o «Equipo») de un corte de gestión. «Del corte»: lo registrado después
-- del corte de gestión anterior del mismo día. `resultados`: cuántas gestiones de cada resultado se registraron
-- en el día (y cuántas esperando anticipo), como las «etiquetas usadas» del sistema anterior.
CREATE TABLE cortes.corte_persona (
  empresa_id         bigint NOT NULL,
  corte_id           bigint NOT NULL,
  tipo               cortes.tipo NOT NULL DEFAULT 'gestion' CHECK (tipo = 'gestion'),
  fila               cortes.fila NOT NULL,
  usuario_id         bigint,
  gestionados_corte  nucleo.conteo NOT NULL,
  gestionados_dia    nucleo.conteo NOT NULL,
  registros_dia      nucleo.conteo NOT NULL,
  confirmados_corte  nucleo.conteo NOT NULL,
  cancelados_corte   nucleo.conteo NOT NULL,
  confirmados_dia    nucleo.conteo NOT NULL,
  cancelados_dia     nucleo.conteo NOT NULL,
  resultados         jsonb NOT NULL DEFAULT '{}',
  CONSTRAINT corte_persona_corte_fk    FOREIGN KEY (empresa_id, corte_id, tipo) REFERENCES cortes.corte (empresa_id, id, tipo) ON DELETE CASCADE,
  CONSTRAINT corte_persona_persona_fk  FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT corte_persona_uk          UNIQUE NULLS NOT DISTINCT (corte_id, fila, usuario_id),
  CONSTRAINT corte_persona_fila_ck     CHECK ((fila = 'persona') = (usuario_id IS NOT NULL))
);

CALL nucleo.aislar_por_empresa('cortes.hora_programada');
CALL nucleo.aislar_por_empresa('cortes.corte');
CALL nucleo.aislar_por_empresa('cortes.corte_persona');

-- CFG-02 · Las horas de omisión del sistema anterior: gestión a las 08:00, 12:00 y 18:00; plataforma, además a
-- las 23:55. Las empresas que ya existen las reciben aquí; las nuevas, al crearse (`cortes::api::sembrar_horas`).
INSERT INTO cortes.hora_programada (empresa_id, tipo, hora)
SELECT e.id, h.tipo::cortes.tipo, h.hora::time
FROM empresas.empresa e
CROSS JOIN (VALUES ('gestion', '08:00'), ('gestion', '12:00'), ('gestion', '18:00'),
                   ('plataforma', '08:00'), ('plataforma', '12:00'), ('plataforma', '18:00'),
                   ('plataforma', '23:55')) AS h (tipo, hora);
