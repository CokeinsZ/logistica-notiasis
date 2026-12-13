-- ENV-09 · Las oficinas propuestas: direcciones «reclama en oficina» que se repiten en 2 pedidos guardados o más de
-- una ciudad y no son de ninguna oficina de la empresa. Las renueva el worker cada hora, que también cuenta los usos de
-- cada oficina (`envios.oficina.usos`). `clave`: el lugar (el municipio o la ciudad escrita) y la dirección para
-- comparar (sin tildes, mayúsculas, puntuación ni la frase). Una descartada sigue así mientras algún pedido tenga la
-- dirección; la que deja de estar en los pedidos se borra. Igual a docs/diseno/esquema.sql.
CREATE TABLE envios.oficina_propuesta (
  id                 bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
  empresa_id         bigint NOT NULL REFERENCES empresas.empresa (id),
  clave              text NOT NULL CHECK (length(clave) BETWEEN 1 AND 800),
  departamento       text NOT NULL DEFAULT '' CHECK (length(departamento) <= 80),
  ciudad             text NOT NULL CHECK (length(ciudad) <= 120),
  municipio_id       integer REFERENCES envios.municipio (id),
  direccion          text NOT NULL CHECK (length(direccion) BETWEEN 1 AND 500),
  transportadora_id  smallint REFERENCES envios.transportadora (id),
  pedidos            nucleo.conteo NOT NULL,
  ultimo_pedido_en   timestamptz NOT NULL,
  descartada_en      timestamptz,
  descartada_por     bigint,
  creado_en          timestamptz NOT NULL DEFAULT now(),
  actualizado_en     timestamptz NOT NULL DEFAULT now(),
  CONSTRAINT oficina_propuesta_uk          UNIQUE (empresa_id, clave),
  CONSTRAINT oficina_propuesta_descarte_ck CHECK ((descartada_en IS NULL) = (descartada_por IS NULL)),
  CONSTRAINT oficina_propuesta_autor_fk    FOREIGN KEY (empresa_id, descartada_por) REFERENCES empresas.miembro (empresa_id, usuario_id)
);

CREATE TRIGGER tocar_actualizado_en BEFORE UPDATE ON envios.oficina_propuesta
  FOR EACH ROW EXECUTE FUNCTION nucleo.tocar_actualizado_en();

CALL nucleo.aislar_por_empresa('envios.oficina_propuesta');
