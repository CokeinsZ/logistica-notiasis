-- Módulo `configuracion` · ajustes generales de cada empresa (una fila por empresa).
-- Dueño: backend/modulos/configuracion. Igual a docs/diseno/esquema.sql.

CREATE SCHEMA configuracion;

CREATE TABLE configuracion.ajustes (
  empresa_id                bigint PRIMARY KEY REFERENCES empresas.empresa (id),
  horario_dia_inicio        time(0) NOT NULL DEFAULT '07:00',
  horario_dia_fin           time(0) NOT NULL DEFAULT '21:00',
  monto_anticipo            nucleo.dinero NOT NULL DEFAULT 5000,
  minutos_espera_reflejo    smallint NOT NULL DEFAULT 60 CHECK (minutos_espera_reflejo BETWEEN 5 AND 1440),
  alerta_precio             boolean NOT NULL DEFAULT true,
  alerta_direccion          boolean NOT NULL DEFAULT false,
  alerta_otro_pedido        boolean NOT NULL DEFAULT false,
  alerta_historial_cliente  boolean NOT NULL DEFAULT false,
  alerta_cantidad           boolean NOT NULL DEFAULT false,
  cantidad_inusual          smallint NOT NULL DEFAULT 4 CHECK (cantidad_inusual BETWEEN 2 AND 100),
  meses_retencion_clientes  smallint CHECK (meses_retencion_clientes BETWEEN 6 AND 120),
  version                   integer NOT NULL DEFAULT 1,   -- concurrencia optimista (If-Match)
  actualizado_en            timestamptz NOT NULL DEFAULT now(),
  actualizado_por           bigint,
  CONSTRAINT ajustes_autor_fk   FOREIGN KEY (empresa_id, actualizado_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT ajustes_horario_ck CHECK (horario_dia_inicio < horario_dia_fin)
);

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON configuracion.ajustes
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();
CALL nucleo.aislar_por_empresa('configuracion.ajustes');
