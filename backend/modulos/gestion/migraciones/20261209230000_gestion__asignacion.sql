-- Módulo `gestion` · quién trabaja cada pedido pendiente (fase 8). Igual a docs/diseno/esquema.sql.
--
-- `cartera` (pedido del usuario, 09/12/2026): qué pedidos atiende cada persona, para tener confirmadoras aparte por
-- cuenta o por país. Cada fila es un país (todas sus cuentas, también las que se conecten después) o una cuenta (su
-- fuente de pedidos). Los pedidos de una cuenta que nadie tiene en su cartera los atiende quien no tiene cartera.
--
-- `asignacion` (GES-15 y GES-16): a quién le toca un pedido. `toma`: «lo estoy gestionando», vence sola; `reparto`:
-- lo repartió un administrador entre las confirmadoras; `manual`: un administrador se lo dio a alguien. Una por
-- pedido; deja de importar cuando el pedido sale de pendiente.

CREATE TYPE gestion.origen_asignacion AS ENUM ('toma', 'reparto', 'manual');

CREATE TABLE gestion.cartera (
  id           bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id   bigint NOT NULL,
  usuario_id   bigint NOT NULL,
  pais         text CHECK (pais ~ '^[A-Z]{2}$'),
  fuente_id    bigint,
  asignada_en  timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT cartera_pais_o_cuenta_ck CHECK ((pais IS NULL) <> (fuente_id IS NULL)),
  CONSTRAINT cartera_uk         UNIQUE NULLS NOT DISTINCT (empresa_id, usuario_id, pais, fuente_id),
  CONSTRAINT cartera_persona_fk FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT cartera_fuente_fk  FOREIGN KEY (empresa_id, fuente_id) REFERENCES pedidos.fuente (empresa_id, id)
);

CREATE TABLE gestion.asignacion (
  pedido_id     bigint PRIMARY KEY,
  empresa_id    bigint NOT NULL,
  usuario_id    bigint NOT NULL,
  origen        gestion.origen_asignacion NOT NULL,
  asignada_en   timestamptz NOT NULL DEFAULT now(),
  asignada_por  bigint,
  vence_en      timestamptz,
  CONSTRAINT asignacion_pedido_fk       FOREIGN KEY (empresa_id, pedido_id) REFERENCES pedidos.pedido (empresa_id, id),
  CONSTRAINT asignacion_persona_fk      FOREIGN KEY (empresa_id, usuario_id) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT asignacion_autor_fk        FOREIGN KEY (empresa_id, asignada_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT asignacion_toma_ck         CHECK ((origen = 'toma') = (vence_en IS NOT NULL)),
  CONSTRAINT asignacion_vencimiento_ck  CHECK (vence_en > asignada_en)
);
CREATE INDEX asignacion_usuario_idx ON gestion.asignacion (empresa_id, usuario_id);

CALL nucleo.aislar_por_empresa('gestion.cartera');
CALL nucleo.aislar_por_empresa('gestion.asignacion');
