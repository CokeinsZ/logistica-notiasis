-- Módulo `clientes` · las marcas de los clientes (CLI-04): requiere anticipo, no despachar, fraude o preferente.
-- Dueño: backend/modulos/clientes. Igual a docs/diseno/esquema.sql.

CREATE TYPE clientes.tipo_marca AS ENUM ('requiere_anticipo', 'no_despachar', 'fraude', 'preferente');

-- Quien gestiona pedidos marca a un cliente con el motivo; la marca sale como alerta en Mi día y en la ficha
-- (GES-14). Retirarla no la borra: queda quién y cuándo. Una vigente por cliente y tipo. Se borran con el cliente
-- (el borrado mensual, cuando se queda sin pedidos).
CREATE TABLE clientes.marca (
  id            bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id    bigint NOT NULL REFERENCES empresas.empresa (id),
  cliente_id    bigint NOT NULL,
  tipo          clientes.tipo_marca NOT NULL,
  motivo        text NOT NULL CHECK (length(btrim(motivo)) BETWEEN 3 AND 500),
  creada_por    bigint NOT NULL,
  creada_en     timestamptz NOT NULL DEFAULT now(),
  retirada_por  bigint,
  retirada_en   timestamptz,
  CONSTRAINT marca_cliente_fk  FOREIGN KEY (empresa_id, cliente_id) REFERENCES clientes.cliente (empresa_id, id),
  CONSTRAINT marca_autor_fk    FOREIGN KEY (empresa_id, creada_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT marca_retiro_fk   FOREIGN KEY (empresa_id, retirada_por) REFERENCES empresas.miembro (empresa_id, usuario_id),
  CONSTRAINT marca_retiro_ck   CHECK ((retirada_por IS NULL) = (retirada_en IS NULL))
);
CREATE UNIQUE INDEX marca_vigente_uk ON clientes.marca (cliente_id, tipo) WHERE retirada_en IS NULL;
-- La llave del cliente: borrar clientes (el borrado mensual) no recorre todas las marcas.
CREATE INDEX marca_cliente_idx ON clientes.marca (empresa_id, cliente_id);

CALL nucleo.aislar_por_empresa('clientes.marca');
