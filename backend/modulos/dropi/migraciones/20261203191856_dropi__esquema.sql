-- Módulo `dropi` · las cuentas de Dropi de cada empresa y la sincronización de sus pedidos (DRO-01 a DRO-14).
-- Es la capa anticorrupción: lo que trae Dropi se traduce y se registra en `pedidos`, que no conoce Dropi.
-- Dueño: backend/modulos/dropi. Solo este módulo escribe en el esquema `dropi`. Igual a docs/diseno/esquema.sql.

CREATE SCHEMA dropi;

-- Países donde opera Dropi (ADR 0014). Cada cuenta es de un país, y de él salen la URL de la API (nunca de la
-- cuenta: así un token no se puede enviar a otro servidor), la moneda, la zona horaria en que llegan las fechas
-- y el formato de los celulares. Catálogo compartido, sin empresa. Por ahora solo Colombia: los demás se
-- agregan al confirmar con un token de ese país su URL, su zona y sus montos.
CREATE TABLE dropi.pais (
  codigo            text PRIMARY KEY CHECK (codigo ~ '^[A-Z]{2}$'),
  nombre            text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 60),
  moneda            text NOT NULL CHECK (moneda ~ '^[A-Z]{3}$'),
  decimales         smallint NOT NULL CHECK (decimales BETWEEN 0 AND 3),
  zona_horaria      text NOT NULL CHECK (length(zona_horaria) BETWEEN 3 AND 60),
  prefijo_telefono  text NOT NULL CHECK (prefijo_telefono ~ '^[0-9]{1,3}$'),
  digitos_celular   smallint NOT NULL CHECK (digitos_celular BETWEEN 7 AND 12),
  url_api           text NOT NULL CHECK (url_api ~ '^https://[a-z0-9.-]+$'),
  activo            boolean NOT NULL DEFAULT true
);
INSERT INTO dropi.pais (codigo, nombre, moneda, decimales, zona_horaria, prefijo_telefono, digitos_celular, url_api)
VALUES ('CO', 'Colombia', 'COP', 0, 'America/Bogota', '57', 10, 'https://api.dropi.co');

CREATE TYPE dropi.estado_ejecucion AS ENUM ('en_curso', 'exitosa', 'parcial', 'fallida');

-- Una cuenta de Dropi de una empresa: un token y la fuente de sus pedidos.
-- - El token va cifrado con AES-256-GCM y la clave VJ_CLAVE_CIFRADO; el dato asociado es «empresa:cuenta»,
--   así no se descifra si se copia a otra fila (ADR 0009). Nunca sale de la API: solo sus últimos 4.
-- - La configuración (DRO-02): cada cuánto corre cada estrategia de día y de noche, y qué horas son «el día»
--   en la zona horaria de su país.
-- - El estado de la sincronización: cuándo corrió por última vez cada estrategia, lo que falta de la
--   conciliación de esta noche y del historial, la última prueba del token, las fallas y la pausa.
-- `version` es para las ediciones del administrador: el worker no la toca.
CREATE TABLE dropi.cuenta (
  id                     bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id             bigint NOT NULL REFERENCES empresas.empresa (id),
  fuente_id              bigint NOT NULL,
  pais                   text NOT NULL REFERENCES dropi.pais (codigo),
  nombre                 text NOT NULL CHECK (length(btrim(nombre)) BETWEEN 2 AND 60),
  token_cifrado          bytea NOT NULL CHECK (octet_length(token_cifrado) BETWEEN 28 AND 4096),
  token_clave_version    smallint NOT NULL DEFAULT 1 CHECK (token_clave_version >= 1),
  token_final            text NOT NULL CHECK (length(token_final) = 4),
  token_rechazado_en     timestamptz,
  activa                 boolean NOT NULL DEFAULT true,
  nuevos_dia_min         smallint NOT NULL DEFAULT 2 CHECK (nuevos_dia_min BETWEEN 1 AND 60),
  nuevos_noche_min       smallint NOT NULL DEFAULT 15 CHECK (nuevos_noche_min BETWEEN 5 AND 240),
  cambios_dia_min        smallint NOT NULL DEFAULT 5 CHECK (cambios_dia_min BETWEEN 2 AND 60),
  cambios_noche_min      smallint NOT NULL DEFAULT 30 CHECK (cambios_noche_min BETWEEN 5 AND 240),
  pendientes_dia_min     smallint NOT NULL DEFAULT 2 CHECK (pendientes_dia_min BETWEEN 1 AND 60),
  dia_desde              smallint NOT NULL DEFAULT 7 CHECK (dia_desde BETWEEN 0 AND 23),
  dia_hasta              smallint NOT NULL DEFAULT 21 CHECK (dia_hasta BETWEEN 1 AND 24),
  historial_desde        date,
  forzada_en             timestamptz,
  nuevos_en              timestamptz,
  cambios_en             timestamptz,
  pendientes_en          timestamptz,
  conciliacion_en        timestamptz,
  conciliacion_dias      date[] NOT NULL DEFAULT '{}',
  conciliacion_cursor    date,
  historial_cursor       date,
  historial_ya           boolean NOT NULL DEFAULT false,
  historial_completo_en  timestamptz,
  prueba_en              timestamptz,
  prueba_ok              boolean,
  prueba_detalle         text CHECK (length(prueba_detalle) <= 300),
  fallos_seguidos        smallint NOT NULL DEFAULT 0 CHECK (fallos_seguidos >= 0),
  pausada_hasta          timestamptz,
  ultimo_error           text CHECK (length(ultimo_error) <= 500),
  version                integer NOT NULL DEFAULT 1,
  creado_en              timestamptz NOT NULL DEFAULT now(),
  actualizado_en         timestamptz NOT NULL DEFAULT now(),
  actualizado_por        bigint,
  CONSTRAINT cuenta_empresa_uk     UNIQUE (empresa_id, id),
  CONSTRAINT cuenta_fuente_uk      UNIQUE (fuente_id),
  CONSTRAINT cuenta_fuente_fk      FOREIGN KEY (empresa_id, fuente_id) REFERENCES pedidos.fuente (empresa_id, id),
  CONSTRAINT cuenta_autor_fk       FOREIGN KEY (empresa_id, actualizado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT cuenta_dia_ck         CHECK (dia_desde < dia_hasta),
  CONSTRAINT cuenta_intervalos_ck  CHECK (nuevos_dia_min <= nuevos_noche_min AND cambios_dia_min <= cambios_noche_min)
);
CREATE UNIQUE INDEX cuenta_nombre_uk ON dropi.cuenta (empresa_id, nucleo.normalizar(nombre));

-- Cada vuelta de la sincronización de una cuenta (DRO-09): qué estrategias corrió, cuántas peticiones hizo y
-- qué cambió. Se borran a los 30 días.
CREATE TABLE dropi.ejecucion (
  id                    bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id            bigint NOT NULL,
  cuenta_id             bigint NOT NULL,
  estrategias           text[] NOT NULL
                        CHECK (estrategias <@ ARRAY['pedidos', 'pendientes', 'nuevos', 'cambios', 'conciliacion', 'historial']),
  solicitada            boolean NOT NULL DEFAULT false,
  estado                dropi.estado_ejecucion NOT NULL DEFAULT 'en_curso',
  iniciada_en           timestamptz NOT NULL DEFAULT now(),
  terminada_en          timestamptz,
  peticiones            nucleo.conteo NOT NULL DEFAULT 0,
  pedidos_recibidos     nucleo.conteo NOT NULL DEFAULT 0,
  pedidos_nuevos        nucleo.conteo NOT NULL DEFAULT 0,
  pedidos_actualizados  nucleo.conteo NOT NULL DEFAULT 0,
  pedidos_retirados     nucleo.conteo NOT NULL DEFAULT 0,
  cambios_de_grupo      nucleo.conteo NOT NULL DEFAULT 0,
  esperas_por_limite    nucleo.conteo NOT NULL DEFAULT 0,
  error                 text CHECK (length(error) <= 1000),
  CONSTRAINT ejecucion_cuenta_fk  FOREIGN KEY (empresa_id, cuenta_id) REFERENCES dropi.cuenta (empresa_id, id),
  CONSTRAINT ejecucion_fin_ck     CHECK ((estado = 'en_curso') = (terminada_en IS NULL))
);
CREATE INDEX ejecucion_cuenta_idx ON dropi.ejecucion (cuenta_id, iniciada_en DESC);
CREATE INDEX ejecucion_vieja_idx  ON dropi.ejecucion (iniciada_en);

-- La conciliación de cada día (DRO-08): cuántos pedidos creados ese día trajo Dropi y cuántos había
-- guardados; lo que faltaba se trajo y lo que sobraba se retiró. Queda la última de cada día.
CREATE TABLE dropi.conciliacion (
  empresa_id    bigint NOT NULL,
  cuenta_id     bigint NOT NULL,
  dia           date NOT NULL,
  en_dropi      nucleo.conteo NOT NULL,
  guardados     nucleo.conteo NOT NULL,
  nuevos        nucleo.conteo NOT NULL,
  actualizados  nucleo.conteo NOT NULL,
  retirados     nucleo.conteo NOT NULL,
  revisado_en   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (cuenta_id, dia),
  CONSTRAINT conciliacion_cuenta_fk FOREIGN KEY (empresa_id, cuenta_id) REFERENCES dropi.cuenta (empresa_id, id)
);

-- Pedidos que una persona pidió traer de Dropi (DRO-07): los atiende la siguiente vuelta de su cuenta.
CREATE TABLE dropi.refresco (
  empresa_id      bigint NOT NULL,
  cuenta_id       bigint NOT NULL,
  id_dropi        bigint NOT NULL,
  solicitado_por  bigint,
  solicitado_en   timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (cuenta_id, id_dropi),
  CONSTRAINT refresco_cuenta_fk  FOREIGN KEY (empresa_id, cuenta_id) REFERENCES dropi.cuenta (empresa_id, id),
  CONSTRAINT refresco_autor_fk   FOREIGN KEY (empresa_id, solicitado_por) REFERENCES empresas.miembro (empresa_id, usuario_id)
);

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON dropi.cuenta
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

CALL nucleo.aislar_por_empresa('dropi.cuenta');
CALL nucleo.aislar_por_empresa('dropi.ejecucion');
CALL nucleo.aislar_por_empresa('dropi.conciliacion');
CALL nucleo.aislar_por_empresa('dropi.refresco');
